//! Pantalla de inicio: proyectos, importación y exportación de paquetes.

use crate::dom::*;
use crate::state::*;
use crate::ui::*;
use crate::{fonts, store};
use std::cell::RefCell;
use std::collections::HashSet;
use vaiven_media::zip;
use wasm_bindgen::JsValue;

pub const FPS: [f64; 9] = [12., 15., 24., 25., 30., 48., 50., 60., 120.];
const RATIOS: [(&str, &str, f64, f64); 6] = [
    ("16:9", "Horizontal", 16., 9.),
    ("9:16", "Vertical", 9., 16.),
    ("1:1", "Cuadrado", 1., 1.),
    ("4:5", "Retrato", 4., 5.),
    ("4:3", "Clásico", 4., 3.),
    ("21:9", "Panorámico", 21., 9.),
];

thread_local!(static HOME: RefCell<Option<El>> = const { RefCell::new(None) });

pub fn build() -> El {
    let grid = div("projects");
    HOME.with(|h| *h.borrow_mut() = Some(grid.clone()));
    let logo = span("logo", "");
    logo.0.set_inner_html("<svg viewBox='0 0 48 48' aria-hidden='true'><path d='M5 24C12 6 20 6 24 24s12 18 19 0' fill='none' stroke='#ff6a3d' stroke-width='5' stroke-linecap='round'/><circle cx='24' cy='24' r='5.500' fill='#ffc247'/></svg>");
    div("home")
        .kid(&el("header", "hero")
            .kid(&logo)
            .kid(&el("h1", "").text("Vaivén"))
            .kid(&div("grow"))
            .kid(&el("button", "btn").attr("type", "button").attr("aria-label", "Importar").kid(&icon("folder")).kid(&span("lbl", "Importar")).click(|| {
                pick_files(".zip,.xml,application/zip,text/xml", false, |v| {
                    if let Some(f) = v.into_iter().next() {
                        spawn(import_project(f));
                    }
                })
            }))
            .kid(&el("button", "btn main").attr("type", "button").attr("aria-label", "Nuevo proyecto").kid(&icon("add")).kid(&span("lbl", "Nuevo proyecto")).click(new_dialog)))
        .kid(&grid)
}

fn when(ms: f64) -> String {
    let m = (js_sys::Date::now() - ms) / 60000.;
    match m {
        m if m < 1. => "ahora mismo".into(),
        m if m < 60. => format!("hace {:.0} min", m.floor()),
        m if m < 1440. => format!("hace {:.0} h", (m / 60.).floor()),
        m => format!("hace {:.0} d", (m / 1440.).floor()),
    }
}

pub async fn refresh() {
    let Some(g) = HOME.with(|h| h.borrow().clone()) else { return };
    let v = match store::projects().await {
        Ok(v) => v,
        Err(e) => {
            toast(&format!("No se pueden leer los proyectos: {e}"));
            vec![]
        }
    };
    let use_ = store::usage().await;
    g.clear();
    if v.is_empty() {
        let _ = g.clone().kid(
            &div("empty")
                .kid(&el("h2", "").text("Aún no hay proyectos"))
                .kid(&el("p", "muted").text("Crea uno nuevo o importa un paquete ZIP o un XML de Alight Motion. Todo se guarda en este navegador."))
                .kid(&btn("Crear el primero", "btn main").click(new_dialog)),
        );
        return;
    }
    for m in v {
        let id = m.id.clone();
        let id2 = m.id.clone();
        let t2 = m.title.clone();
        let th = div("pthumb").css("aspect-ratio", "4/3");
        let th = if m.thumb.starts_with("data:image/") {
            th.kid(&el("img", "").attr("src", &m.thumb).attr("alt", ""))
        } else {
            th
        };
        let _ = g.clone().kid(
            &el("article", "project")
                .kid(&el("button", "popen").attr("type", "button").attr("aria-label", &format!("Abrir {}", m.title)).kid(&th).click(move || {
                    let id = id.clone();
                    spawn(open(id))
                }))
                .kid(&div("pinfo")
                    .kid(&div("").kid(&span("ptitle", &m.title)).kid(&span(
                        "muted",
                        &format!("{}×{} · {} fps · {} · {}", m.w, m.h, m.fps, crate::timeline::clock(m.dur, m.fps), when(m.modified)),
                    )))
                    .kid(&ibtn("more", "Opciones del proyecto", "ghost").click(move || menu(id2.clone(), t2.clone())))),
        );
    }
    if let Some((u, q)) = use_ {
        let _ = g.kid(&el("p", "muted usage").text(&format!("Almacenamiento usado: {:.0} MB de {:.1} GB disponibles en este navegador", u / 1e6, q / 1e9)));
    }
}

fn menu(id: String, title: String) {
    let (b, root) = sheet(&title, "small");
    let (r1, r2, r3) = (root.clone(), root.clone(), root);
    let (i1, i2, i3) = (id.clone(), id.clone(), id);
    let t = title.clone();
    let _ = b.kid(&div("stack").kids(&[
        btn("Cambiar nombre", "btn wide").click(move || {
            r1.remove();
            let id = i1.clone();
            prompt("Nombre del proyecto", &t, move |v| {
                let id = id.clone();
                spawn(async move {
                    if let Ok((mut p, th)) = store::load(&id).await {
                        p.title = v;
                        if let Err(e) = store::save(&p, &th).await {
                            toast(&e)
                        }
                        refresh().await;
                    }
                })
            })
        }),
        btn("Duplicar", "btn wide").click(move || {
            r2.remove();
            let id = i2.clone();
            spawn(async move {
                if let Err(e) = duplicate_project(&id).await {
                    toast(&e)
                }
                refresh().await;
            })
        }),
        btn("Eliminar", "btn wide danger").click(move || {
            r3.remove();
            let id = i3.clone();
            confirm("Eliminar proyecto", &format!("«{title}» y sus archivos se borrarán de este navegador. No se puede deshacer."), "Eliminar", move || {
                let id = id.clone();
                spawn(async move {
                    if let Err(e) = store::remove_project(&id).await {
                        toast(&e)
                    }
                    refresh().await;
                })
            })
        }),
    ]));
}

async fn duplicate_project(id: &str) -> Result<(), String> {
    let (mut p, th) = store::load(id).await?;
    let n = uid();
    for m in &p.media {
        if let Some(b) = store::media(id, m.id).await {
            store::put_media(&n, m.id, &b).await?;
        }
    }
    p.id = n;
    p.title += " (copia)";
    p.modified = js_sys::Date::now();
    store::save(&p, &th).await
}

fn new_dialog() {
    let (b, root) = sheet("Nuevo proyecto", "");
    // Proporción, lado menor, fps e índice de fondo.
    let st = Rc::new(RefCell::new((if mobile() { 1usize } else { 0 }, 1080f64, 30f64, 0usize)));
    let dims = span("dims", "");
    let calc = |s: &(usize, f64, f64, usize)| {
        let (_, _, x, y) = RATIOS[s.0];
        let k = s.1 / x.min(y);
        (((x * k) / 2.).round() * 2., ((y * k) / 2.).round() * 2.)
    };
    let upd = {
        let (st, dims) = (st.clone(), dims.clone());
        move || {
            let (w, h) = calc(&st.borrow());
            dims.set(&format!("{w} × {h} píxeles"));
        }
    };
    upd();
    let name = el("input", "field").attr("type", "text").attr("aria-label", "Nombre").attr("placeholder", "Mi animación").on("keydown", |e| e.stop_propagation());
    let mut rg = div("ratios");
    let cards: Rc<RefCell<Vec<El>>> = Rc::default();
    let first = st.borrow().0;
    for (i, (r, l, x, y)) in RATIOS.iter().enumerate() {
        let k = 34. / x.max(*y);
        let f = div("frame").css("width", &format!("{}px", x * k)).css("height", &format!("{}px", y * k));
        let (st, upd, cards2) = (st.clone(), upd.clone(), cards.clone());
        let c = el("button", "ratio").attr("type", "button").kid(&div("fbox").kid(&f)).kid(&span("", r)).kid(&span("muted", l)).click(move || {
            st.borrow_mut().0 = i;
            cards2.borrow().iter().enumerate().for_each(|(k, c)| c.class("on", k == i));
            upd()
        });
        c.class("on", i == first);
        cards.borrow_mut().push(c.clone());
        rg = rg.kid(&c);
    }
    let res = [480., 720., 1080., 1440., 2160.];
    let (s1, u1, s2, s3) = (st.clone(), upd.clone(), st.clone(), st.clone());
    let n2 = name.clone();
    let _ = b
        .kid(&name)
        .kid(&rg)
        .kid(&widgets::select("Resolución", &["480p", "720p", "1080p", "1440p", "4K"].map(String::from), 2, move |i| {
            s1.borrow_mut().1 = res[i];
            u1()
        }))
        .kid(&widgets::select("Fotogramas por segundo", &FPS.map(|f| f.to_string()), 4, move |i| s2.borrow_mut().2 = FPS[i]))
        .kid(&widgets::select("Fondo", &["Negro", "Blanco", "Transparente", "Verde croma"].map(String::from), 0, move |i| s3.borrow_mut().3 = i))
        .kid(&div("row end").kid(&dims).kid(&div("grow")).kid(&btn("Crear", "btn main").click(move || {
            let s = *st.borrow();
            let (w, h) = calc(&s);
            let t = n2.input().value();
            let mut p = Project::new(&uid(), if t.trim().is_empty() { "Mi animación" } else { t.trim() }, w, h, s.2);
            p.bg = [[0., 0., 0., 1.], [1.; 4], [0.; 4], [0., 0.8, 0.2, 1.]][s.3];
            p.created = js_sys::Date::now();
            p.modified = p.created;
            root.remove();
            spawn(async move {
                if let Err(e) = store::save(&p, "").await {
                    toast(&e)
                }
                enter(p, String::new()).await;
            })
        })));
}

pub async fn open(id: String) {
    match store::load(&id).await {
        Ok((p, t)) => enter(p, t).await,
        Err(e) => toast(&e),
    }
}

/// Abre el editor con un proyecto.
pub async fn enter(p: Project, thumb: String) {
    // El motor gráfico se crea una sola vez, al abrir el primer proyecto.
    if app(|a| a.gfx.is_none()) {
        let c: HtmlCanvasElement = app(|a| a.ui.as_ref().map(|u| u.canvas.0.clone().unchecked_into())).expect("interfaz");
        let gl = win().location().search().is_ok_and(|s| s.contains("gl=1"));
        match crate::gfx::Gfx::new(crate::gfx::Target::Canvas(c), gl).await {
            Ok(g) => app(|a| a.gfx = Some(g)),
            Err(e) => {
                let (b, _) = sheet("Sin aceleración gráfica", "small");
                let _ = b.kid(&el("p", "").text(&e)).kid(&el("p", "muted").text("Vaivén necesita WebGPU o WebGL2. Actualiza el navegador o activa la aceleración por hardware en sus ajustes."));
                return;
            }
        }
    }
    let p = Rc::new(p);
    let q = p.clone();
    app(|a| {
        a.bank.reset();
        a.audio.stop();
        a.audio.buf.clear();
        a.audio.peaks.clear();
        a.doc = p;
        a.hist = Default::default();
        a.path.clear();
        a.sel.clear();
        a.time = 0.;
        a.zoom = 1.;
        a.pan = [0., 0.];
        a.thumb = thumb;
        a.rev += 1;
        a.tool = Tool::Select;
        a.tl.scroll = [0., 0.];
        if let Some(g) = &mut a.gfx {
            g.r.clear_cache();
        }
        if let Some(b) = doc().body() {
            let _ = b.class_list().add_1("editing");
        }
        let d = a.dur();
        if d > 0. {
            a.tl.fit(d);
        }
        if let Some(u) = &a.ui {
            u.saved(true);
        }
        place_stage(a);
        a.redraw(true);
    });
    load_assets(q).await;
}

pub fn leave_editor() {
    spawn(async {
        app(|a| {
            if a.playing {
                a.stop()
            }
            stage::finish_pen(a);
        });
        save_now().await;
        if let Some(b) = doc().body() {
            let _ = b.class_list().remove_1("editing");
        }
        app(|a| {
            a.doc = Rc::new(Project::new("", "", 1080., 1080., 30.));
            a.sel.clear();
            a.path.clear();
            a.bank.reset();
            a.audio.buf.clear();
            a.drop_frames();
        });
        refresh().await;
    });
}

// --------------------------------------------------------- importar/exportar

fn blob(parts: &[Vec<u8>], mime: &str) -> Option<Blob> {
    let a = js_sys::Array::new();
    for p in parts {
        a.push(&js_sys::Uint8Array::from(p.as_slice()));
    }
    let o = web_sys::BlobPropertyBag::new();
    o.set_type(mime);
    Blob::new_with_u8_array_sequence_and_options(&a, &o).ok()
}

pub fn export_xml() {
    let (x, t) = app(|a| (xml::export(&a.doc, &|m| m.name.clone()), a.doc.title.clone()));
    if let Some(b) = blob(&[x.into_bytes()], "text/xml") {
        download(&b, &format!("{}.xml", safe_name(&t)));
        toast("XML exportado. Los efectos sin equivalente se guardan con identificadores de Vaivén");
    }
}

/// ZIP con el proyecto completo: JSON fiel, XML interoperable, medios y fuentes.
pub async fn export_package() {
    save_now().await;
    let p = app(|a| a.doc.clone());
    toast("Preparando el paquete…");
    let file = |m: &Media| format!("medios/{}_{}", m.id, m.name.replace(['/', '\\'], "_"));
    let mut z = zip::ZipWriter::new();
    let Ok(j) = serde_json::to_string(&*p) else { return };
    z.add("proyecto.json", j.as_bytes());
    z.add("proyecto.xml", xml::export(&p, &|m| file(m)).as_bytes());
    for m in &p.media {
        if let Some(b) = store::media(&p.id, m.id).await {
            if let Ok(a) = wait(b.array_buffer()).await {
                z.add(&file(m), &js_sys::Uint8Array::new(&a).to_vec());
            }
        }
    }
    let used = fonts::used(&p);
    for (n, b) in fonts::custom().into_iter().filter(|f| used.contains(&f.0)) {
        if let Ok(a) = wait(b.array_buffer()).await {
            z.add(&format!("fuentes/{n}"), &js_sys::Uint8Array::new(&a).to_vec());
        }
    }
    if let Some(b) = blob(&z.finish(), "application/zip") {
        download(&b, &format!("{}.vaiven.zip", safe_name(&p.title)));
    }
}

fn mime_of(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "m4a" | "aac" => "audio/mp4",
        _ => "application/octet-stream",
    }
}

pub async fn import_project(f: File) {
    let r = import_inner(f).await;
    match r {
        Ok((p, warns)) => {
            save_now().await;
            let miss = p.media.iter().filter(|m| m.missing).count();
            enter(p, String::new()).await;
            if !warns.is_empty() || miss > 0 {
                let (b, _) = sheet("Proyecto importado", "");
                let mut b = b;
                if miss > 0 {
                    b = b.kid(&el("p", "").text(&format!("Faltan {miss} archivo(s) multimedia. Ubícalos en los ajustes del proyecto (sin capas seleccionadas).")));
                }
                let mut u = el("ul", "warns");
                for w in warns {
                    u = u.kid(&el("li", "").text(&w));
                }
                let _ = b.kid(&u).kid(&btn("Invertir el orden de las capas", "btn").click(|| {
                    app(|a| a.edit(|p, _| p.layers.reverse()));
                    close_sheets();
                })).kid(&el("p", "muted").text("Úsalo si las capas aparecen apiladas al revés."));
            }
        }
        Err(e) => toast(&format!("No se pudo importar: {e}")),
    }
}

async fn import_inner(f: File) -> Result<(Project, Vec<String>), String> {
    let b = wait(f.array_buffer()).await?;
    let bytes = js_sys::Uint8Array::new(&b).to_vec();
    let id = uid();
    let mut files: Vec<(String, Vec<u8>)> = vec![];
    let (mut p, warns) = if bytes.starts_with(b"PK") {
        files = zip::read(&bytes)?;
        drop(bytes);
        if let Some(j) = files.iter().find(|f| f.0 == "proyecto.json") {
            let p: Project = serde_json::from_slice(&j.1).map_err(|e| format!("paquete dañado ({e})"))?;
            (p, vec![])
        } else {
            let x = files
                .iter()
                .find(|f| f.0.to_lowercase().ends_with(".xml") && String::from_utf8_lossy(&f.1).contains("<scene"))
                .ok_or("el ZIP no contiene un proyecto")?;
            let (p, r) = xml::import(&String::from_utf8_lossy(&x.1), &id, true)?;
            (p, r.warnings)
        }
    } else {
        let (p, r) = xml::import(&String::from_utf8_lossy(&bytes), &id, true)?;
        (p, r.warnings)
    };
    p.id = id.clone();
    p.created = js_sys::Date::now();
    p.modified = p.created;
    let mut done = HashSet::new();
    let base = |s: &str| s.rsplit('/').next().unwrap_or(s).to_lowercase();
    let mut metas = p.media.clone();
    for m in &mut metas {
        m.missing = true;
        // Coincidencia por id del paquete propio o por nombre de archivo.
        let hit = files.iter().find(|f| f.0.starts_with(&format!("medios/{}_", m.id))).or_else(|| files.iter().find(|f| base(&f.0) == base(&m.name)));
        let Some((name, data)) = hit else { continue };
        let Some(b) = blob(std::slice::from_ref(data), mime_of(name)) else { continue };
        if done.insert(m.id) {
            relink_meta(m, &b, name).await;
            store::put_media(&id, m.id, &b).await?;
            m.missing = false;
        }
    }
    p.media = metas;
    for (n, d) in files.iter().filter_map(|f| Some((f.0.strip_prefix("fuentes/")?, &f.1))) {
        if let Some(b) = blob(std::slice::from_ref(d), "font/ttf") {
            store::put_value("fonts", n, &JsValue::from(b.clone())).await?;
            fonts::add_custom(n, b);
        }
    }
    store::save(&p, "").await?;
    Ok((p, warns))
}

/// Completa tamaño y duración reales de un medio.
async fn relink_meta(m: &mut Media, b: &Blob, name: &str) {
    let kind = crate::media::guess_kind(&b.type_(), name).unwrap_or(m.kind);
    if let Ok(r) = crate::media::probe(b, kind).await {
        m.kind = kind;
        if kind != MediaKind::Audio {
            (m.w, m.h) = (r.w, r.h);
        }
        if r.dur > 0. {
            m.dur = r.dur;
        }
        if let Some(i) = r.bitmap {
            i.close();
        }
    }
    m.mime = b.type_();
    m.audio = kind != MediaKind::Image;
}

/// Sustituye un archivo que falta.
pub fn relink(id: Id) {
    pick_files("image/*,video/*,audio/*", false, move |v| {
        let Some(f) = v.into_iter().next() else { return };
        spawn(async move {
            let Some((pid, mut m)) = app(|a| Some((a.doc.id.clone(), a.doc.media(id)?.clone()))) else { return };
            relink_meta(&mut m, &f, &f.name()).await;
            m.name = f.name();
            m.missing = false;
            if let Err(e) = store::put_media(&pid, id, &f).await {
                toast(&e);
                return;
            }
            let m2 = m.clone();
            app(|a| {
                a.edit(|p, _| {
                    if let Some(q) = p.media.iter_mut().find(|q| q.id == id) {
                        *q = m2;
                    }
                })
            });
            attach(m, f.into()).await;
        })
    });
}
