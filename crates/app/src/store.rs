//! Persistencia en IndexedDB: proyectos, archivos multimedia, tipografías y ajustes.

use crate::dom::*;
use js_sys::{Array, Promise};
use std::cell::RefCell;
use wasm_bindgen::{prelude::*, JsCast};
use web_sys::{Blob, IdbDatabase, IdbOpenDbRequest, IdbRequest, IdbTransactionMode};

thread_local!(static DB: RefCell<Option<IdbDatabase>> = const { RefCell::new(None) });
const STORES: [&str; 4] = ["projects", "media", "fonts", "settings"];

fn request(r: &IdbRequest) -> Promise {
    let r = r.clone();
    Promise::new(&mut |ok, no| {
        r.set_onsuccess(Some(&ok));
        r.set_onerror(Some(&no));
    })
}

pub async fn open() -> Result<(), String> {
    if DB.with(|d| d.borrow().is_some()) {
        return Ok(());
    }
    let f = win().indexed_db().map_err(err)?.ok_or("IndexedDB no está disponible")?;
    let r: IdbOpenDbRequest = f.open_with_u32("vaiven", 1).map_err(err)?;
    let q = r.clone();
    let up = Closure::once_into_js(move || {
        if let Ok(db) = q.result().map(|d| d.unchecked_into::<IdbDatabase>()) {
            for s in STORES {
                let _ = db.create_object_store(s);
            }
        }
    });
    r.set_onupgradeneeded(Some(up.unchecked_ref()));
    wait(request(&r)).await?;
    let db: IdbDatabase = r.result().map_err(err)?.unchecked_into();
    DB.with(|d| *d.borrow_mut() = Some(db));
    Ok(())
}

fn store(name: &str, write: bool) -> Result<web_sys::IdbObjectStore, String> {
    DB.with(|d| {
        let d = d.borrow();
        let db = d.as_ref().ok_or("almacenamiento cerrado")?;
        let m = if write { IdbTransactionMode::Readwrite } else { IdbTransactionMode::Readonly };
        db.transaction_with_str_and_mode(name, m).and_then(|t| t.object_store(name)).map_err(err)
    })
}
pub async fn put_value(name: &str, key: &str, v: &JsValue) -> Result<(), String> {
    let r = store(name, true)?.put_with_key(v, &key.into()).map_err(err)?;
    wait(request(&r)).await.map(|_| ()).map_err(|e| {
        if e.contains("uota") {
            "No queda espacio de almacenamiento en el navegador".into()
        } else {
            e
        }
    })
}
pub async fn get_value(name: &str, key: &str) -> Result<JsValue, String> {
    let r = store(name, false)?.get(&key.into()).map_err(err)?;
    wait(request(&r)).await?;
    r.result().map_err(err)
}
pub async fn delete(name: &str, key: &str) -> Result<(), String> {
    let r = store(name, true)?.delete(&key.into()).map_err(err)?;
    wait(request(&r)).await.map(|_| ())
}
async fn all(name: &str, keys: bool) -> Result<Vec<JsValue>, String> {
    let s = store(name, false)?;
    let r = if keys { s.get_all_keys() } else { s.get_all() }.map_err(err)?;
    wait(request(&r)).await?;
    Ok(Array::from(&r.result().map_err(err)?).to_vec())
}

#[derive(Clone, Debug)]
pub struct Meta {
    pub id: String,
    pub title: String,
    pub w: f64,
    pub h: f64,
    pub fps: f64,
    pub dur: f64,
    pub modified: f64,
    pub thumb: String,
}

pub async fn projects() -> Result<Vec<Meta>, String> {
    let mut v: Vec<Meta> = all("projects", false)
        .await?
        .iter()
        .map(|o| {
            let s = |k: &str| get(o, k).as_string().unwrap_or_default();
            let n = |k: &str| get(o, k).as_f64().unwrap_or(0.);
            Meta {
                id: s("id"),
                title: s("title"),
                w: n("w"),
                h: n("h"),
                fps: n("fps"),
                dur: n("dur"),
                modified: n("modified"),
                thumb: s("thumb"),
            }
        })
        .collect();
    v.sort_by(|a, b| b.modified.total_cmp(&a.modified));
    Ok(v)
}
pub async fn save(p: &vaiven_core::Project, thumb: &str) -> Result<(), String> {
    let json = serde_json::to_string(p).map_err(|e| e.to_string())?;
    let o = obj(&[
        ("id", p.id.as_str().into()),
        ("title", p.title.as_str().into()),
        ("w", p.w.into()),
        ("h", p.h.into()),
        ("fps", p.fps.into()),
        ("dur", p.dur().into()),
        ("modified", p.modified.into()),
        ("thumb", thumb.into()),
        ("json", json.as_str().into()),
    ]);
    put_value("projects", &p.id, &o).await
}
pub async fn load(id: &str) -> Result<(vaiven_core::Project, String), String> {
    let o = get_value("projects", id).await?;
    let j = get(&o, "json").as_string().ok_or("El proyecto no existe")?;
    let p = serde_json::from_str(&j).map_err(|e| format!("Proyecto dañado: {e}"))?;
    Ok((p, get(&o, "thumb").as_string().unwrap_or_default()))
}
pub fn media_key(project: &str, id: u64) -> String {
    format!("{project}/{id}")
}
pub async fn put_media(project: &str, id: u64, b: &Blob) -> Result<(), String> {
    put_value("media", &media_key(project, id), b).await
}
pub async fn media(project: &str, id: u64) -> Option<Blob> {
    get_value("media", &media_key(project, id)).await.ok()?.dyn_into().ok()
}
pub async fn remove_project(id: &str) -> Result<(), String> {
    delete("projects", id).await?;
    let pre = format!("{id}/");
    for k in all("media", true).await? {
        if let Some(k) = k.as_string().filter(|k| k.starts_with(&pre)) {
            delete("media", &k).await?;
        }
    }
    Ok(())
}
pub async fn fonts() -> Vec<(String, Blob)> {
    let (Ok(k), Ok(v)) = (all("fonts", true).await, all("fonts", false).await) else { return vec![] };
    k.iter().zip(v).filter_map(|(k, v)| Some((k.as_string()?, v.dyn_into().ok()?))).collect()
}
/// Espacio usado y cuota en bytes.
pub async fn usage() -> Option<(f64, f64)> {
    let e = wait(win().navigator().storage().estimate().ok()?).await.ok()?;
    Some((get(&e, "usage").as_f64()?, get(&e, "quota").as_f64()?))
}
