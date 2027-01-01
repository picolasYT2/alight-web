//! Armazón de la interfaz: editor, hojas emergentes, avisos y atajos.

pub mod browse;
pub mod color;
pub mod curve;
pub mod export;
pub mod home;
pub mod panel;
pub mod widgets;

use crate::dom::*;
use crate::state::*;
use crate::{fonts, stage, store, timeline};
use std::cell::Cell;
use std::rc::Rc;
use vaiven_core::edit;
use vaiven_core::path::{Contour, Path};
use vaiven_core::*;
use wasm_bindgen::JsCast;
use web_sys::{Blob, CanvasRenderingContext2d, File, HtmlCanvasElement};

pub struct Ui {
    pub editor: El,
    pub stage: El,
    pub canvas: El,
    pub overlay: HtmlCanvasElement,
    pub overlay_ctx: CanvasRenderingContext2d,
    /// Tamaño y posición (px CSS) de la composición dentro del escenario.
    pub stage_size: Cell<[f64; 2]>,
    pub stage_origin: Cell<[f64; 2]>,
    dock: El,
    title: El,
    status: El,
    play: El,
    undo: El,
    redo: El,
    looped: El,
    snap: El,
    crumbs: El,
    badge: El,
    actions: El,
    tools: [(Tool, El); 3],
    pen_ok: El,
    was_playing: Cell<bool>,
}

impl Ui {
    pub fn saved(&self, ok: bool) {
        self.status.set(if ok { "Guardado" } else { "Sin guardar" });
        self.status.class("bad", !ok);
    }
    /// Miniatura JPEG de lo que muestra el lienzo.
    pub fn snapshot(&self) -> String {
        let c = self.canvas.0.unchecked_ref::<HtmlCanvasElement>();
        let (w, h) = (c.width() as f64, c.height() as f64);
        let k = 320. / w.max(h).max(1.);
        let t: HtmlCanvasElement = match doc().create_element("canvas") {
            Ok(e) => e.unchecked_into(),
            Err(_) => return String::new(),
        };
        t.set_width((w * k).max(1.) as u32);
        t.set_height((h * k).max(1.) as u32);
        if let Ok(Some(x)) = t.get_context("2d") {
            crate::media::call_draw(&x, c, (w * k).max(1.), (h * k).max(1.));
        }
        t.to_data_url_with_type("image/jpeg").unwrap_or_default()
    }
}

// ------------------------------------------------------------------ avisos

pub fn toast(msg: &str) {
    if let Some(b) = doc().body() {
        let t = div("toast").attr("role", "status").text(msg);
        let _ = b.append_child(&t.0);
        spawn(async move {
            sleep(3600).await;
            t.class("out", true);
            sleep(250).await;
            t.remove();
        });
    }
}

/// Hoja modal. Devuelve el cuerpo y la raíz (para cerrarla).
pub fn sheet(title: &str, class: &str) -> (El, El) {
    let body = div("sheet-body");
    let back = div(&format!("veil {class}"));
    let b2 = back.clone();
    let b3 = back.clone();
    let head = div("sheet-head")
        .kid(&el("h2", "").text(title))
        .kid(&ibtn("close", "Cerrar", "ghost").click(move || b2.remove()));
    let card = div("sheet")
        .attr("role", "dialog")
        .attr("aria-label", title)
        .kid(&head)
        .kid(&body)
        .on("pointerdown", |e| e.stop_propagation());
    let back = back.kid(&card).on("pointerdown", move |_| b3.remove());
    if let Some(b) = doc().body() {
        let _ = b.append_child(&back.0);
    }
    (body, back)
}
pub fn close_sheets() -> bool {
    match doc().query_selector(".veil:last-of-type") {
        Ok(Some(e)) => {
            e.remove();
            true
        }
        _ => false,
    }
}

pub fn confirm(title: &str, text: &str, yes: &str, f: impl FnMut() + 'static) {
    let (b, root) = sheet(title, "small");
    let r2 = root.clone();
    let mut f = f;
    let _ = b.kid(&el("p", "muted").text(text)).kid(
        &div("row end")
            .kid(&btn("Cancelar", "btn").click(move || root.remove()))
            .kid(&btn(yes, "btn danger").click(move || {
                r2.remove();
                f()
            })),
    );
}
pub fn prompt(title: &str, val: &str, mut f: impl FnMut(String) + 'static) {
    let (b, root) = sheet(title, "small");
    let i = el("input", "field").attr("type", "text").attr("value", val).attr("aria-label", title);
    let i2 = i.clone();
    let mut go = move || {
        let v = i2.input().value().trim().to_string();
        if !v.is_empty() {
            f(v);
        }
        root.remove();
    };
    let go = Rc::new(std::cell::RefCell::new(move || go()));
    let g2 = go.clone();
    let i = i.on("keydown", move |e| {
        let e: web_sys::KeyboardEvent = e.unchecked_into();
        e.stop_propagation();
        if e.key() == "Enter" {
            (g2.borrow_mut())()
        }
    });
    let _ = b.kid(&i).kid(&div("row end").kid(&btn("Aceptar", "btn main").click(move || (go.borrow_mut())())));
    let _ = i.0.focus();
    i.input().select();
}

/// Selector de archivos del sistema.
pub fn pick_files(accept: &str, multiple: bool, f: impl FnOnce(Vec<File>) + 'static) {
    let i = el("input", "hidden").attr("type", "file").attr("accept", accept);
    i.input().set_multiple(multiple);
    let i2 = i.clone();
    let mut f = Some(f);
    let i = i.on("change", move |_| {
        let v: Vec<File> = i2.input().files().map(|l| (0..l.length()).filter_map(|k| l.get(k)).collect()).unwrap_or_default();
        if let (Some(f), false) = (f.take(), v.is_empty()) {
            f(v)
        }
        i2.remove();
    });
    // Safari exige que el control esté en el documento.
    if let Some(b) = doc().body() {
        let _ = b.append_child(&i.0);
    }
    i.0.click();
}

/// Descarga un archivo generado.
pub fn download(b: &Blob, name: &str) {
    if let Ok(u) = web_sys::Url::create_object_url_with_blob(b) {
        let a = el("a", "hidden").attr("href", &u).attr("download", name);
        if let Some(body) = doc().body() {
            let _ = body.append_child(&a.0);
        }
        a.0.click();
        a.remove();
        spawn(async move {
            sleep(60_000).await;
            let _ = web_sys::Url::revoke_object_url(&u);
        });
    }
}
pub fn safe_name(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).collect();
    let t = t.trim().to_string();
    if t.is_empty() {
        "vaiven".into()
    } else {
        t
    }
}

// ------------------------------------------------------------------ editor

pub fn build() -> Ui {
    let title = el("button", "title").attr("type", "button").attr("title", "Cambiar nombre").click(|| {
        let t = app(|a| a.doc.title.clone());
        prompt("Nombre del proyecto", &t, |v| app(|a| a.edit(|p, _| p.title = v)))
    });
    let status = span("status", "");
    let undo = ibtn("undo", "Deshacer", "ghost").click(|| app(|a| a.undo()));
    let redo = ibtn("redo", "Rehacer", "ghost").click(|| app(|a| a.redo()));
    let bar = el("header", "bar").kids(&[
        ibtn("back", "Volver a proyectos", "ghost").click(home::leave_editor),
        title.clone(),
        status.clone(),
        div("grow"),
        undo.clone(),
        redo.clone(),
        ibtn("gear", "Ajustes del proyecto", "ghost").click(|| {
            app(|a| a.select(None, false));
        }),
        el("button", "btn main").attr("type", "button").attr("aria-label", "Exportar").kid(&icon("export")).kid(&span("lbl", "Exportar")).click(export::open),
    ]);

    let canvas = el("canvas", "gpu");
    let ov = el("canvas", "overlay").attr("aria-label", "Lienzo de edición");
    let overlay: HtmlCanvasElement = ov.0.clone().unchecked_into();
    let overlay_ctx = overlay.get_context("2d").ok().flatten().expect("2d").unchecked_into();
    let crumbs = div("crumbs");
    let badge = div("badge");
    let pen_ok = btn("Terminar trazado", "btn main penok").click(|| app(stage::finish_pen));
    let stage_el = div("stage").kids(&[canvas.clone(), ov.clone(), crumbs.clone(), badge.clone(), pen_ok.clone()]);
    stage::mount(&ov);

    let play = ibtn("play", "Reproducir", "play").click(toggle_play);
    let looped = ibtn("loop", "Repetir", "ghost").click(|| {
        app(|a| {
            a.looping = !a.looping;
            a.dirty.sync = true;
        })
    });
    let snap = ibtn("magnet", "Imantar", "ghost").click(|| {
        app(|a| {
            a.snap = !a.snap;
            a.dirty.sync = true;
        })
    });
    let tool = |t: Tool, ic: &str, l: &str| {
        (t, ibtn(ic, l, "ghost").click(move || app(|a| stage::set_tool(a, if a.tool == t { Tool::Select } else { t }))))
    };
    let tools = [tool(Tool::Draw, "draw", "Dibujar"), tool(Tool::Pen, "pen", "Pluma"), tool(Tool::Nodes, "nodes", "Editar nodos")];
    let transport = div("transport").kids(&[
        el("button", "addbtn").attr("type", "button").attr("aria-label", "Añadir capa").kid(&icon("add")).click(browse::add_menu),
        tools[0].1.clone(),
        tools[1].1.clone(),
        div("grow"),
        ibtn("prev", "Fotograma clave anterior", "ghost").click(|| app(|a| jump(a, -1))),
        play.clone(),
        ibtn("next", "Fotograma clave siguiente", "ghost").click(|| app(|a| jump(a, 1))),
        div("grow"),
        looped.clone(),
        snap.clone(),
        ibtn("mark", "Marcador en el cabezal", "ghost wide").click(|| {
            app(|a| {
                let t = a.doc.snap(a.time);
                a.edit(|p, _| {
                    if let Some(i) = p.marks.iter().position(|m| (m - t).abs() < 5.) {
                        p.marks.remove(i);
                    } else {
                        p.marks.push(t);
                        p.marks.sort_by(f64::total_cmp);
                    }
                })
            })
        }),
        ibtn("fit", "Ajustar vista", "ghost").click(|| {
            app(|a| {
                a.zoom = 1.;
                a.pan = [0., 0.];
                let d = a.dur();
                a.tl.fit(d);
                place_stage(a);
                a.dirty.timeline = true;
            })
        }),
    ]);
    let act = |ic: &str, l: &str, f: fn(&mut App)| {
        el("button", "act").attr("type", "button").attr("title", l).kid(&icon(ic)).kid(&span("", l)).click(move || app(f))
    };
    let actions = div("actions").attr("role", "toolbar").attr("aria-label", "Acciones de capa").kids(&[
        act("split", "Dividir", |a| split(a)),
        act("trim_l", "Recortar inicio", |a| trim_here(a, true)),
        act("trim_r", "Recortar final", |a| trim_here(a, false)),
        act("copy", "Duplicar", duplicate),
        act("trash", "Eliminar", delete),
        act("group", "Agrupar", |a| group(a, false)),
        act("mask", "Enmascarar", |a| group(a, true)),
        act("ungroup", "Desagrupar", ungroup),
        act("lock", "Bloquear", |a| {
            let on = a.layer().is_some_and(|l| !l.locked);
            a.edit_sel(|l| l.locked = on)
        }),
        act("copy", "Copiar", copy),
        act("paste", "Pegar", |_| spawn(async { paste().await })),
        act("fx", "Pegar estilo", paste_style),
    ]);
    let tl = el("canvas", "tl").attr("aria-label", "Línea de tiempo").attr("tabindex", "0");
    let dock = el("aside", "dock").attr("aria-label", "Propiedades");
    let low = div("low").kids(&[transport, actions.clone(), tl.clone()]);
    let editor = div("editor").kids(&[bar, stage_el.clone(), low, dock.clone()]);
    timeline::mount(&tl);
    Ui {
        editor,
        stage: stage_el,
        canvas,
        overlay,
        overlay_ctx,
        stage_size: Cell::new([100., 100.]),
        stage_origin: Cell::new([0., 0.]),
        dock,
        title,
        status,
        play,
        undo,
        redo,
        looped,
        snap,
        crumbs,
        badge,
        actions,
        tools,
        pen_ok,
        was_playing: Cell::new(false),
    }
}

/// Coloca el lienzo según el tamaño disponible, el zoom y el desplazamiento.
pub fn place_stage(a: &mut App) {
    let (w, h) = (a.scene().w, a.scene().h);
    let Some(u) = &a.ui else { return };
    let (sw, sh) = (u.stage.0.client_width() as f64, u.stage.0.client_height() as f64);
    let m = if mobile() { 12. } else { 36. };
    let k = ((sw - m) / w).min((sh - m) / h).max(0.01) * a.zoom;
    let (cw, ch) = (w * k, h * k);
    let lim = [(sw + cw) / 2. - 40., (sh + ch) / 2. - 40.];
    a.pan = [a.pan[0].clamp(-lim[0].abs(), lim[0].abs()), a.pan[1].clamp(-lim[1].abs(), lim[1].abs())];
    let o = [(sw - cw) / 2. + a.pan[0], (sh - ch) / 2. + a.pan[1]];
    u.stage_size.set([cw, ch]);
    u.stage_origin.set(o);
    let s = u.canvas.0.style();
    for (k, v) in [("left", o[0]), ("top", o[1]), ("width", cw), ("height", ch)] {
        let _ = s.set_property(k, &format!("{v:.2}px"));
    }
    a.dirty.preview = true;
    a.dirty.sync = true;
}

pub fn rebuild(a: &mut App) {
    a.binds.clear();
    let Some(d) = a.ui.as_ref().map(|u| u.dock.clone()) else { return };
    let y = d.0.scroll_top();
    d.clear();
    panel::build(a, &d);
    d.0.set_scroll_top(y);
    place_stage(a);
    let Some(u) = a.ui.as_ref() else { return };
    u.crumbs.clear();
    if !a.path.is_empty() {
        let mut ls = &a.doc.layers;
        let mut c = u.crumbs.clone().kid(&btn("Escena", "crumb").click(|| {
            app(|a| {
                while !a.path.is_empty() {
                    a.leave()
                }
            })
        }));
        for (i, id) in a.path.iter().enumerate() {
            let Some(l) = edit::find(ls, *id) else { break };
            let depth = i + 1;
            c = c.kid(&btn(&l.name, "crumb").click(move || {
                app(|a| {
                    while a.path.len() > depth {
                        a.leave()
                    }
                })
            }));
            if let Kind::Group(g) = &l.kind {
                ls = &g.layers;
            }
        }
        let _ = c.kid(&ibtn("up", "Salir del grupo", "ghost").click(|| app(|a| a.leave())));
    }
}

/// Estado de botones e indicadores que cambian sin reconstruir paneles.
pub fn sync(a: &App) {
    let Some(u) = &a.ui else { return };
    u.title.set(&a.doc.title);
    let (ud, rd) = a.hist.can();
    for (b, on) in [(&u.undo, ud), (&u.redo, rd)] {
        b.0.toggle_attribute_with_force("disabled", !on).ok();
    }
    if u.was_playing.replace(a.playing) != a.playing {
        u.play.0.set_inner_html(&crate::icons::svg(if a.playing { "pause" } else { "play" }));
        let _ = u.play.0.set_attribute("aria-label", if a.playing { "Pausar" } else { "Reproducir" });
    }
    u.looped.class("on", a.looping);
    u.snap.class("on", a.snap);
    u.actions.class("off", a.sel.is_empty());
    for (t, b) in &u.tools {
        b.class("on", a.tool == *t);
    }
    u.stage.class("drawing", matches!(a.tool, Tool::Draw | Tool::Pen));
    u.pen_ok.class("show", a.tool == Tool::Pen && stage::pen_active());
    let be = a.gfx.as_ref().map_or("", |g| g.backend());
    u.badge.set(&if a.playing {
        format!("{be} · {:.0} fps · {}%", a.fps_real.min(a.doc.fps.max(60.)), (LEVELS[a.level] * 100.) as i32)
    } else {
        format!("{be} · {:.0}%", u.stage_size.get()[0] / a.scene().w * 100.)
    });
}

// ---------------------------------------------------------------- acciones

pub fn toggle_play() {
    app(|a| if a.playing { a.stop() } else { a.play() })
}
/// Salta al fotograma clave o límite anterior/siguiente.
pub fn jump(a: &mut App, dir: i32) {
    let t = a.local();
    let mut v: Vec<f64> = match a.layer() {
        Some(l) => l.key_times(None).iter().map(|k| k + l.start).chain([l.start, l.end - a.doc.frame()]).collect(),
        None => a.scene().layers.iter().flat_map(|l| [l.start, l.end]).collect(),
    };
    v.sort_by(f64::total_cmp);
    let e = a.doc.frame() * 0.6;
    let to = if dir > 0 { v.into_iter().find(|x| *x > t + e) } else { v.into_iter().rev().find(|x| *x < t - e) };
    let off = edit::offset(&a.doc, &a.path);
    let end = a.dur();
    a.seek(off + to.unwrap_or(if dir > 0 { end } else { 0. }));
}
pub fn split(a: &mut App) {
    let t = a.doc.snap(a.local());
    let ids = a.sel.clone();
    let n = a.edit(|p, path| edit::split(p, path, &ids, t));
    if n.is_empty() {
        toast("Coloca el cabezal dentro de la capa para dividirla");
    } else {
        a.sel = n;
        a.dirty.panel = true;
    }
}
fn trim_here(a: &mut App, left: bool) {
    let t = a.local();
    let ids = a.sel.clone();
    a.edit(|p, path| ids.iter().for_each(|i| timeline::trim(p, path, *i, left, t)));
}
pub fn duplicate(a: &mut App) {
    let ids = a.sel.clone();
    a.sel = a.edit(|p, path| edit::duplicate(p, path, &ids));
    a.dirty.panel = true;
}
pub fn delete(a: &mut App) {
    let ids = std::mem::take(&mut a.sel);
    a.edit(|p, path| edit::delete(p, path, &ids));
    a.redraw(true);
}
pub fn group(a: &mut App, mask: bool) {
    let ids = a.sel.clone();
    if mask && ids.len() < 2 {
        toast("Selecciona al menos dos capas: la superior será la máscara");
        return;
    }
    if let Some(g) = a.edit(|p, path| edit::group(p, path, &ids, mask)) {
        a.sel = vec![g];
        a.dirty.panel = true;
    }
}
pub fn ungroup(a: &mut App) {
    if let Some(id) = a.primary() {
        let v = a.edit(|p, path| edit::ungroup(p, path, id));
        if v.is_empty() {
            toast("Selecciona un grupo para desagruparlo");
        } else {
            a.sel = v;
            a.dirty.panel = true;
        }
    }
}
pub fn copy(a: &mut App) {
    let layers: Vec<Layer> = a.scene().layers.iter().filter(|l| a.sel.contains(&l.id)).cloned().collect();
    if layers.is_empty() {
        return;
    }
    let mut ids = vec![];
    edit::walk(&layers, &mut |l| ids.extend(l.media()));
    let media = a.doc.media.iter().filter(|m| ids.contains(&m.id)).cloned().collect();
    toast(if layers.len() == 1 { "Capa copiada" } else { "Capas copiadas" });
    a.clip = Some(Clip_ { layers, project: a.doc.id.clone(), media });
}
fn remap_media(ls: &mut [Layer], map: &[(Id, Id)]) {
    for l in ls {
        let m = |i: &mut Id| {
            if let Some(q) = map.iter().find(|q| q.0 == *i) {
                *i = q.1;
            }
        };
        if let Some(i) = &mut l.fill.media {
            m(i);
        }
        match &mut l.kind {
            Kind::Audio { media } => m(media),
            Kind::Group(g) => remap_media(&mut g.layers, map),
            _ => {}
        }
    }
}
/// Pega en el cabezal; entre proyectos también copia los archivos.
pub async fn paste() {
    let Some((mut ls, from, media, to)) =
        app(|a| a.clip.as_ref().map(|c| (c.layers.clone(), c.project.clone(), c.media.clone(), a.doc.id.clone())))
    else {
        return;
    };
    let mut map = vec![];
    let mut add = vec![];
    if from != to {
        for m in media {
            let id = app(|a| Rc::make_mut(&mut a.doc).new_id());
            map.push((m.id, id));
            if let Some(b) = store::media(&from, m.id).await {
                let _ = store::put_media(&to, id, &b).await;
                add.push((Media { id, ..m }, b));
            }
        }
        remap_media(&mut ls, &map);
    }
    app(|a| {
        let t = a.doc.snap(a.local());
        let s = ls.iter().map(|l| l.start).fold(f64::MAX, f64::min);
        let metas: Vec<Media> = add.iter().map(|m| m.0.clone()).collect();
        let ids = a.edit(|p, path| {
            p.media.extend(metas);
            edit::reid(p, &mut ls);
            let keep: Vec<Id> = edit::layers_mut(p, path).iter().chain(&ls).map(|l| l.id).collect();
            for l in &mut ls {
                l.start += t - s;
                l.end += t - s;
                l.parent = l.parent.filter(|q| keep.contains(q));
            }
            let ids: Vec<Id> = ls.iter().map(|l| l.id).collect();
            let v = edit::layers_mut(p, path);
            v.splice(0..0, ls);
            ids
        });
        a.sel = ids;
        a.redraw(true);
    });
    for (m, b) in add {
        attach(m, b).await;
    }
}
fn paste_style(a: &mut App) {
    let Some(src) = a.clip.as_ref().and_then(|c| c.layers.first()).cloned() else {
        toast("Copia antes la capa cuyo estilo quieres usar");
        return;
    };
    let ids = a.sel.clone();
    a.edit(|p, path| {
        let mut n = p.next_id;
        for l in edit::layers_mut(p, path).iter_mut().filter(|l| ids.contains(&l.id)) {
            edit::paste_style(&src, l, &mut n);
        }
        p.next_id = n;
    });
}

/// Inserta una capa nueva encima de la selección, en el cabezal.
pub fn add_layer(a: &mut App, name: &str, kind: Kind, dur: f64, f: impl FnOnce(&mut Layer)) -> Id {
    let t = a.doc.snap(a.local());
    let (w, h) = (a.scene().w, a.scene().h);
    let at = a.primary().and_then(|i| a.scene().layers.iter().position(|l| l.id == i)).unwrap_or(0);
    let first = a.scene().layers.is_empty();
    let id = a.edit(|p, path| {
        let id = p.new_id();
        let mut l = Layer::new(id, name, kind, w / 2., h / 2., t, t + dur);
        f(&mut l);
        edit::layers_mut(p, path).insert(at, l);
        id
    });
    a.sel = vec![id];
    a.tool = Tool::Select;
    if first {
        let d = a.dur().max(4000.);
        a.tl.fit(d);
    }
    a.redraw(true);
    id
}
/// Crea una capa vectorial a partir de contornos en coordenadas de composición.
pub fn add_path(a: &mut App, cs: Vec<Contour>, name: &str) {
    let b = Path::from_contours(&cs).bounds().unwrap_or([0., 0., 1., 1.]);
    let c = [(b[0] + b[2]) / 2., (b[1] + b[3]) / 2.];
    let cs: Vec<Contour> = cs
        .into_iter()
        .map(|mut k| {
            for n in &mut k.nodes {
                n.p = [n.p[0] - c[0], n.p[1] - c[1]];
            }
            k
        })
        .collect();
    let closed = cs.iter().all(|c| c.closed);
    let wd = (a.scene().w.min(a.scene().h) / 90.).max(2.);
    let tool = a.tool;
    add_layer(a, name, Kind::Path { contours: cs, even_odd: false }, 3000., |l| {
        l.tf = Transform::at(c[0], c[1]);
        if closed {
            l.fill = Fill::solid([1., 0.416, 0.239, 1.]);
        } else {
            l.fill.kind = FillKind::None;
            l.strokes = vec![Stroke::new(wd, [1., 1., 1., 1.])];
        }
    });
    a.tool = tool;
}

/// Guarda archivos en el proyecto y crea sus capas.
pub async fn import_files(files: Vec<File>) {
    for f in files {
        let name = f.name();
        let low = name.to_lowercase();
        if low.ends_with(".xml") || low.ends_with(".zip") {
            home::import_project(f).await;
            return;
        }
        if [".ttf", ".otf", ".woff", ".woff2"].iter().any(|e| low.ends_with(e)) {
            import_font(f).await;
            continue;
        }
        let Some(kind) = crate::media::guess_kind(&f.type_(), &name) else {
            toast(&format!("«{name}» no es un formato compatible"));
            continue;
        };
        let pr = match crate::media::probe(&f, kind).await {
            Ok(p) => p,
            Err(e) => {
                toast(&format!("«{name}»: {e}"));
                continue;
            }
        };
        let (pid, id) = app(|a| {
            let d = Rc::make_mut(&mut a.doc);
            (d.id.clone(), d.new_id())
        });
        if let Err(e) = store::put_media(&pid, id, &f).await {
            toast(&e);
            continue;
        }
        let mut dur = pr.dur;
        let mut has = kind != MediaKind::Image;
        if kind != MediaKind::Image {
            // Decodifica ya el audio: permite conocer su duración y dibujar la onda.
            if let Some(c) = app(|a| a.audio.context()) {
                let b = crate::audio::decode(c, f.clone().into()).await;
                if kind == MediaKind::Audio {
                    match &b {
                        Some(b) => dur = b.duration() * 1000.,
                        None => {
                            toast(&format!("«{name}»: audio no compatible"));
                            let _ = store::delete("media", &store::media_key(&pid, id)).await;
                            continue;
                        }
                    }
                }
                has = b.is_some();
                app(|a| a.audio.store(id, b));
            }
        }
        let mime = f.type_();
        let m = Media { id, name: name.clone(), mime, kind, w: pr.w, h: pr.h, dur, audio: has, missing: false };
        app(|a| {
            if a.doc.id != pid {
                return;
            }
            a.bank.add(id, f.clone().into(), pr.bitmap);
            let (w, h) = (a.scene().w, a.scene().h);
            let m2 = m.clone();
            let short: String = name.rsplit_once('.').map_or(name.as_str(), |n| n.0).chars().take(40).collect();
            let (k, d) = match kind {
                MediaKind::Audio => (Kind::Audio { media: id }, dur),
                _ => {
                    let s = (w / pr.w).min(h / pr.h);
                    (Kind::Shape(Shape::new("rect", (pr.w * s).round(), (pr.h * s).round())), if dur > 0. { dur } else { 3000. })
                }
            };
            // El medio se registra en el mismo paso de deshacer que la capa.
            let t = a.doc.snap(a.local());
            let at = a.primary().and_then(|i| a.scene().layers.iter().position(|l| l.id == i)).unwrap_or(0);
            let first = a.scene().layers.is_empty();
            let lid = a.edit(|p, path| {
                p.media.push(m2);
                let lid = p.new_id();
                let d = (d / p.frame()).round().max(1.) * p.frame();
                let mut l = Layer::new(lid, &short, k, w / 2., h / 2., t, t + d);
                if kind != MediaKind::Audio {
                    l.fill = Fill::media(id);
                }
                edit::layers_mut(p, path).insert(at, l);
                lid
            });
            a.sel = vec![lid];
            if first {
                let d = a.dur();
                a.tl.fit(d.max(1000.));
            }
            a.redraw(true);
        });
        if kind != MediaKind::Audio {
            let b: Blob = f.into();
            spawn(async move {
                let v = crate::media::thumbs(b, kind).await;
                app(|a| {
                    a.bank.thumbs.insert(id, v);
                    a.dirty.timeline = true;
                });
            });
        }
    }
}

pub async fn import_font(f: File) {
    let name = f.name().rsplit_once('.').map_or(f.name(), |n| n.0.to_string()).replace(['"', '\\'], "");
    if let Err(e) = store::put_value("fonts", &name, &f).await {
        toast(&e);
        return;
    }
    fonts::add_custom(&name, f.into());
    if fonts::load(name.clone()).await {
        app(|a| {
            let n = name.clone();
            a.edit_layer(|l| {
                if let Kind::Text(t) = &mut l.kind {
                    t.font = n;
                }
            });
            a.redraw(true);
        });
        toast(&format!("Tipografía «{name}» añadida"));
    } else {
        let _ = store::delete("fonts", &name).await;
        toast("No se pudo leer la tipografía");
    }
}

/// Atajos de teclado, arrastrar y soltar, y cambios de tamaño.
pub fn global_events() {
    listen(&win(), "resize", |_| app(|a| {
        if a.ui.is_some() {
            place_stage(a);
            a.dirty.timeline = true;
        }
    }));
    listen(&doc(), "visibilitychange", |_| {
        if get(&doc(), "hidden").as_bool() == Some(true) {
            app(|a| {
                if a.playing {
                    a.stop()
                }
            });
            spawn(save_now());
        }
    });
    listen_active(&doc(), "dragover", |e| e.prevent_default());
    listen_active(&doc(), "drop", |e| {
        e.prevent_default();
        let d: web_sys::DragEvent = e.unchecked_into();
        if let Some(l) = d.data_transfer().and_then(|t| t.files()) {
            let v: Vec<File> = (0..l.length()).filter_map(|i| l.get(i)).collect();
            if app(|a| !a.doc.id.is_empty()) {
                spawn(import_files(v));
            } else if let Some(f) = v.into_iter().next() {
                spawn(home::import_project(f));
            }
        }
    });
    listen(&doc(), "keydown", |e| {
        let k: web_sys::KeyboardEvent = e.clone().unchecked_into();
        let typing = e.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()).is_some_and(|t| matches!(t.tag_name().as_str(), "INPUT" | "TEXTAREA" | "SELECT"));
        if k.key() == "Escape" {
            if !close_sheets() {
                app(|a| {
                    if a.tool != Tool::Select {
                        stage::set_tool(a, Tool::Select)
                    } else {
                        a.select(None, false)
                    }
                });
            }
            return;
        }
        if typing || app(|a| a.doc.id.is_empty()) {
            return;
        }
        let c = k.ctrl_key() || k.meta_key();
        let key = k.key().to_lowercase();
        let mut used = true;
        match (c, key.as_str()) {
            (false, " ") => toggle_play(),
            (true, "z") if k.shift_key() => app(|a| a.redo()),
            (true, "z") => app(|a| a.undo()),
            (true, "y") => app(|a| a.redo()),
            (true, "d") => app(duplicate),
            (true, "c") => app(copy),
            (true, "x") => app(|a| {
                copy(a);
                delete(a)
            }),
            (true, "v") => spawn(async { paste().await }),
            (true, "g") if k.shift_key() => app(ungroup),
            (true, "g") => app(|a| group(a, false)),
            (true, "a") => app(|a| {
                a.sel = a.scene().layers.iter().map(|l| l.id).collect();
                a.redraw(true);
            }),
            (true, "e") => export::open(),
            (false, "delete" | "backspace") => app(delete),
            (false, "s") => app(split),
            (false, "[") => app(|a| trim_here(a, true)),
            (false, "]") => app(|a| trim_here(a, false)),
            (false, "home") => app(|a| a.seek(0.)),
            (false, "end") => app(|a| {
                let d = a.dur();
                a.seek(d)
            }),
            (false, "arrowleft" | "arrowright") => app(|a| {
                let n = a.doc.frame() * if k.shift_key() { 10. } else { 1. };
                let t = a.time + if key == "arrowleft" { -n } else { n };
                a.seek(t)
            }),
            (false, ",") => app(|a| jump(a, -1)),
            (false, ".") => app(|a| jump(a, 1)),
            _ => used = false,
        }
        if used {
            e.prevent_default();
        }
    });
}
