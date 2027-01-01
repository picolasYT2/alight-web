//! Tipografías incluidas (licencias abiertas) e importadas por el usuario.

use crate::dom::*;
use std::cell::RefCell;
use std::collections::HashMap;
use wasm_bindgen::JsCast;
use web_sys::{Blob, FontFace, FontFaceDescriptors, FontFaceSet};

/// Familia, archivo(s) `peso→fichero` y si es variable.
pub struct Family {
    pub name: &'static str,
    pub files: &'static [(u16, &'static str)],
    pub variable: bool,
}
const fn var(name: &'static str, f: &'static [(u16, &'static str)]) -> Family {
    Family { name, files: f, variable: true }
}
const fn fix(name: &'static str, f: &'static [(u16, &'static str)]) -> Family {
    Family { name, files: f, variable: false }
}
pub static FAMILIES: &[Family] = &[
    var("Inter", &[(400, "inter")]),
    var("Montserrat", &[(400, "montserrat")]),
    fix("Poppins", &[(400, "poppins-400"), (700, "poppins-700"), (900, "poppins-900")]),
    var("Archivo", &[(400, "archivo")]),
    var("Space Grotesk", &[(400, "space-grotesk")]),
    var("Oswald", &[(400, "oswald")]),
    fix("Bebas Neue", &[(400, "bebas-neue")]),
    fix("Anton", &[(400, "anton")]),
    fix("Bangers", &[(400, "bangers")]),
    fix("Righteous", &[(400, "righteous")]),
    var("Orbitron", &[(400, "orbitron")]),
    fix("Press Start 2P", &[(400, "press-start-2p")]),
    var("JetBrains Mono", &[(400, "jetbrains-mono")]),
    var("Playfair Display", &[(400, "playfair-display")]),
    fix("DM Serif Display", &[(400, "dm-serif-display")]),
    fix("Lobster", &[(400, "lobster")]),
    fix("Pacifico", &[(400, "pacifico")]),
    var("Caveat", &[(400, "caveat")]),
    fix("Permanent Marker", &[(400, "permanent-marker")]),
    fix("Shrikhand", &[(400, "shrikhand")]),
];

thread_local! {
    static STATE: RefCell<HashMap<String, bool>> = RefCell::new(HashMap::new());
    static CUSTOM: RefCell<Vec<(String, Blob)>> = const { RefCell::new(vec![]) };
}

fn set() -> Option<FontFaceSet> {
    let g = js_sys::global();
    let d = get(&g, "document");
    let f = get(if d.is_undefined() { &g } else { &d }, "fonts");
    f.dyn_into::<FontFaceSet>().ok()
}

/// Carga una familia incluida o importada. Devuelve `true` si cambió algo.
pub async fn load(name: String) -> bool {
    if STATE.with(|s| s.borrow().contains_key(&name)) {
        return false;
    }
    STATE.with(|s| s.borrow_mut().insert(name.clone(), false));
    let mut faces = vec![];
    if let Some(f) = FAMILIES.iter().find(|f| f.name == name) {
        for (w, file) in f.files {
            let d = FontFaceDescriptors::new();
            d.set_weight(&if f.variable { "100 900".to_string() } else { w.to_string() });
            faces.push(FontFace::new_with_str_and_descriptors(&name, &format!("url(/fonts/{file}.woff2)"), &d));
        }
    } else if let Some(b) = CUSTOM.with(|c| c.borrow().iter().find(|f| f.0 == name).map(|f| f.1.clone())) {
        if let Ok(a) = wait(b.array_buffer()).await {
            faces.push(FontFace::new_with_array_buffer(&name, a.unchecked_ref()));
        }
    }
    let mut ok = false;
    for f in faces.into_iter().flatten() {
        if let Ok(p) = f.load() {
            if wait(p).await.is_ok() {
                if let Some(s) = set() {
                    let _ = s.add(&f);
                    ok = true;
                }
            }
        }
    }
    STATE.with(|s| s.borrow_mut().insert(name, true));
    ok
}
pub fn add_custom(name: &str, b: Blob) {
    CUSTOM.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|f| f.0 != name);
        c.push((name.into(), b));
    });
    STATE.with(|s| s.borrow_mut().remove(name));
}
pub fn custom() -> Vec<(String, Blob)> {
    CUSTOM.with(|c| c.borrow().clone())
}
/// Familias de texto usadas por el proyecto.
pub fn used(p: &vaiven_core::Project) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    vaiven_core::edit::walk(&p.layers, &mut |l| {
        if let vaiven_core::Kind::Text(t) = &l.kind {
            if !v.contains(&t.font) {
                v.push(t.font.clone());
            }
        }
    });
    v
}
