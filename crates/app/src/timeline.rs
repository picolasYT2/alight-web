//! Línea de tiempo multicapa dibujada en Canvas 2D, con gestos de ratón y táctiles.

use crate::dom::*;
use crate::raster::css;
use crate::state::*;
use std::collections::HashSet;
use vaiven_core::edit;
use vaiven_core::*;
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d as Ctx, HtmlCanvasElement, PointerEvent};

const RULER: f64 = 30.;
const HANDLE: f64 = 16.;

enum Drag {
    /// Gesto aún sin decidir: posición inicial y qué había debajo.
    Pending { x: f64, y: f64, hit: Hit, at: f64, touch: bool },
    Scrub,
    Pan { x: f64, y: f64, s: [f64; 2] },
    Move { x: f64, start: f64, end: f64 },
    TrimL { x: f64, t: f64 },
    TrimR { x: f64, t: f64 },
    Key { t: f64, x: f64, cur: f64 },
    Order { id: Id },
    Pinch { d: f64, z: f64, t: f64 },
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Ruler,
    Eye(Id),
    Head(Id),
    Body(Id),
    Left(Id),
    Right(Id),
    Key(Id, f64),
    Empty,
}

pub struct Timeline {
    pub canvas: Option<HtmlCanvasElement>,
    ctx: Option<Ctx>,
    /// Desplazamiento: ms y px.
    pub scroll: [f64; 2],
    /// Píxeles por milisegundo.
    pub z: f64,
    w: f64,
    h: f64,
    drag: Option<Drag>,
    ptrs: Vec<(i32, f64, f64)>,
    guide: Option<f64>,
}
impl Default for Timeline {
    fn default() -> Self {
        Timeline { canvas: None, ctx: None, scroll: [0., 0.], z: 0.09, w: 0., h: 0., drag: None, ptrs: vec![], guide: None }
    }
}

impl Timeline {
    fn head(&self) -> f64 {
        if self.w < 620. {
            92.
        } else {
            190.
        }
    }
    fn row(&self) -> f64 {
        if self.w < 620. {
            40.
        } else {
            36.
        }
    }
    fn x(&self, t: f64) -> f64 {
        self.head() + 12. + (t - self.scroll[0]) * self.z
    }
    fn t(&self, x: f64) -> f64 {
        (x - self.head() - 12.) / self.z + self.scroll[0]
    }
    fn clamp(&mut self, rows: usize, dur: f64) {
        let max = (rows as f64 * self.row() + 60. - (self.h - RULER)).max(0.);
        self.scroll[1] = self.scroll[1].clamp(0., max);
        let vis = (self.w - self.head()) / self.z;
        self.scroll[0] = self.scroll[0].clamp(0., (dur + vis * 0.5 - vis * 0.6).max(0.));
    }
    /// Ajusta la escala para ver todo el proyecto.
    pub fn fit(&mut self, dur: f64) {
        self.z = ((self.w - self.head() - 40.) / dur.max(500.)).clamp(0.002, 2.);
        self.scroll[0] = 0.;
    }
    pub fn zoom_at(&mut self, k: f64, x: f64) {
        let t = self.t(x);
        self.z = (self.z * k).clamp(0.002, 4.);
        self.scroll[0] += t - self.t(x);
    }
}

fn hit(a: &App, x: f64, y: f64, touch: bool) -> Hit {
    let tl = &a.tl;
    if y < RULER {
        return Hit::Ruler;
    }
    let i = ((y - RULER + tl.scroll[1]) / tl.row()).floor() as usize;
    let Some(l) = a.scene().layers.get(i) else { return Hit::Empty };
    if x < tl.head() {
        return if x < 30. { Hit::Eye(l.id) } else { Hit::Head(l.id) };
    }
    let (x0, x1) = (tl.x(l.start), tl.x(l.end));
    if a.sel.contains(&l.id) && !l.locked {
        let ky = (y - RULER + tl.scroll[1]) - i as f64 * tl.row();
        if ky > tl.row() * 0.5 {
            let r = if touch { 14. } else { 7. };
            let near = l
                .key_times(None)
                .into_iter()
                .filter(|k| (tl.x(l.start + k) - x).abs() <= r)
                .min_by(|p, q| (tl.x(l.start + p) - x).abs().total_cmp(&(tl.x(l.start + q) - x).abs()));
            if let Some(k) = near {
                return Hit::Key(l.id, k);
            }
        }
        // Los tiradores sobresalen para no estorbar en clips cortos.
        let inner = (HANDLE * 0.5).min((x1 - x0) / 4.);
        if x >= x0 - HANDLE && x <= x0 + inner {
            return Hit::Left(l.id);
        }
        if x >= x1 - inner && x <= x1 + HANDLE {
            return Hit::Right(l.id);
        }
    }
    if x >= x0 && x <= x1 {
        Hit::Body(l.id)
    } else {
        Hit::Empty
    }
}

fn local_xy(c: &HtmlCanvasElement, e: &PointerEvent) -> (f64, f64) {
    let r = c.get_bounding_client_rect();
    (e.client_x() as f64 - r.left(), e.client_y() as f64 - r.top())
}

pub fn mount(c: &El) {
    let cv: HtmlCanvasElement = c.0.clone().unchecked_into();
    app(|a| {
        a.tl.ctx = cv.get_context("2d").ok().flatten().map(|x| x.unchecked_into());
        a.tl.canvas = Some(cv.clone());
    });
    let (c1, c2) = (cv.clone(), cv.clone());
    let _ = c.clone().pointer("pointerdown", move |e| {
        let _ = c1.set_pointer_capture(e.pointer_id());
        let (x, y) = local_xy(&c1, &e);
        app(|a| down(a, &e, x, y));
    })
    .pointer("pointermove", move |e| {
        let (x, y) = local_xy(&c2, &e);
        let cur = app(|a| mv(a, &e, x, y));
        let _ = c2.style().set_property("cursor", cur);
    })
    .pointer("pointerup", |e| up(&e, false))
    .pointer("pointercancel", |e| up(&e, true))
    .on("contextmenu", |e| e.prevent_default())
    .on("dblclick", |e| {
        e.prevent_default();
        app(|a| {
            let g = a.layer().and_then(|l| matches!(l.kind, Kind::Group(_)).then_some(l.id));
            if let Some(g) = g {
                a.enter(g);
            }
        });
    });
    let c3 = cv.clone();
    listen_active(&cv, "wheel", move |e| {
        e.prevent_default();
        let w: web_sys::WheelEvent = e.unchecked_into();
        let r = c3.get_bounding_client_rect();
        let x = w.client_x() as f64 - r.left();
        app(|a| {
            if w.ctrl_key() || w.meta_key() {
                a.tl.zoom_at((-w.delta_y() * 0.004).exp(), x);
            } else if w.shift_key() {
                a.tl.scroll[0] += w.delta_y() / a.tl.z;
            } else {
                a.tl.scroll[0] += w.delta_x() / a.tl.z;
                a.tl.scroll[1] += w.delta_y();
            }
            a.dirty.timeline = true;
        });
    });
}

fn down(a: &mut App, e: &PointerEvent, x: f64, y: f64) {
    a.tl.ptrs.retain(|p| p.0 != e.pointer_id());
    a.tl.ptrs.push((e.pointer_id(), x, y));
    if a.tl.ptrs.len() == 2 {
        a.cancel();
        a.tl.guide = None;
        let (p, q) = (a.tl.ptrs[0], a.tl.ptrs[1]);
        let t = a.tl.t((p.1 + q.1) / 2.);
        a.tl.drag = Some(Drag::Pinch { d: (p.1 - q.1).abs().max(20.), z: a.tl.z, t });
        return;
    }
    let touch = e.pointer_type() == "touch";
    let h = hit(a, x, y, touch);
    if e.button() == 1 {
        a.tl.drag = Some(Drag::Pan { x, y, s: a.tl.scroll });
        return;
    }
    if h == Hit::Ruler {
        a.tl.drag = Some(Drag::Scrub);
        scrub(a, x);
        return;
    }
    a.tl.drag = Some(Drag::Pending { x, y, hit: h, at: now(), touch });
    if touch {
        // Pulsación larga: reordenar desde la cabecera o añadir a la selección.
        let (id, t0) = (e.pointer_id(), now());
        spawn(async move {
            sleep(420).await;
            app(|a| {
                let Some(Drag::Pending { hit, at, .. }) = &a.tl.drag else { return };
                if (at - t0).abs() > 5. || a.tl.ptrs.first().map(|p| p.0) != Some(id) {
                    return;
                }
                match *hit {
                    Hit::Head(i) => {
                        a.select(Some(i), false);
                        a.tl.drag = Some(Drag::Order { id: i });
                    }
                    Hit::Body(i) | Hit::Left(i) | Hit::Right(i) => {
                        a.select(Some(i), true);
                        a.tl.drag = None;
                    }
                    _ => {}
                }
                if let Ok(f) = get(&win().navigator(), "vibrate").dyn_into::<js_sys::Function>() {
                    let _ = f.call1(&win().navigator(), &12.into());
                }
                a.dirty.timeline = true;
            })
        });
    }
}

fn scrub(a: &mut App, x: f64) {
    let off = edit::offset(&a.doc, &a.path);
    let t = a.tl.t(x);
    let tol = 6. / a.tl.z;
    let snap = if a.snap && !a.playing {
        let mut p = edit::snap_points(&a.doc, a.scene().layers, &[], -1e9);
        if let Some(l) = a.layer() {
            p.extend(l.key_times(None).iter().map(|k| k + l.start));
        }
        edit::snap_to(t, &p, tol * 0.7)
    } else {
        None
    };
    a.seek(snap.unwrap_or(t) + off);
}

fn start_drag(a: &mut App, h: Hit, x: f64, y: f64, dx: f64, dy: f64, touch: bool) -> Drag {
    let pan = Drag::Pan { x, y, s: a.tl.scroll };
    let scene_layer = |a: &App, id: Id| edit::find(a.scene().layers, id).cloned();
    match h {
        Hit::Head(id) if !touch && dy.abs() > dx.abs() => {
            a.select(Some(id), false);
            Drag::Order { id }
        }
        Hit::Body(id) if dx.abs() >= dy.abs() && (!touch || a.sel.contains(&id)) => {
            if !a.sel.contains(&id) {
                a.select(Some(id), false);
            }
            match scene_layer(a, id) {
                Some(l) if !l.locked => {
                    a.begin();
                    Drag::Move { x, start: l.start, end: l.end }
                }
                _ => pan,
            }
        }
        Hit::Left(id) | Hit::Right(id) => match scene_layer(a, id) {
            Some(l) => {
                // El tirador actúa sobre la capa tocada.
                a.sel.retain(|s| *s != id);
                a.sel.push(id);
                a.begin();
                if matches!(h, Hit::Left(_)) {
                    Drag::TrimL { x, t: l.start }
                } else {
                    Drag::TrimR { x, t: l.end }
                }
            }
            None => pan,
        },
        Hit::Key(id, t) => {
            a.sel.retain(|s| *s != id);
            a.sel.push(id);
            a.begin();
            Drag::Key { t, x, cur: t }
        }
        _ => pan,
    }
}

fn mv(a: &mut App, e: &PointerEvent, x: f64, y: f64) -> &'static str {
    if let Some(p) = a.tl.ptrs.iter_mut().find(|p| p.0 == e.pointer_id()) {
        (p.1, p.2) = (x, y);
    }
    let Some(d) = a.tl.drag.take() else {
        return match hit(a, x, y, false) {
            Hit::Left(_) | Hit::Right(_) | Hit::Ruler | Hit::Key(..) => "ew-resize",
            Hit::Body(_) => "grab",
            Hit::Head(_) | Hit::Eye(_) => "pointer",
            Hit::Empty => "default",
        };
    };
    a.dirty.timeline = true;
    let next = match d {
        Drag::Pending { x: x0, y: y0, hit: h, at, touch } => {
            let (dx, dy) = (x - x0, y - y0);
            if dx.hypot(dy) < if touch { 9. } else { 4. } {
                Drag::Pending { x: x0, y: y0, hit: h, at, touch }
            } else {
                start_drag(a, h, x, y, dx, dy, touch)
            }
        }
        Drag::Scrub => {
            scrub(a, x);
            Drag::Scrub
        }
        Drag::Pan { x: x0, y: y0, s } => {
            a.tl.scroll = [s[0] - (x - x0) / a.tl.z, s[1] - (y - y0)];
            Drag::Pan { x: x0, y: y0, s }
        }
        Drag::Pinch { d, z, t } => {
            if a.tl.ptrs.len() >= 2 {
                let (p, q) = (a.tl.ptrs[0], a.tl.ptrs[1]);
                a.tl.z = (z * (p.1 - q.1).abs().max(20.) / d).clamp(0.002, 4.);
                let cx = (p.1 + q.1) / 2.;
                a.tl.scroll[0] += t - a.tl.t(cx);
            }
            Drag::Pinch { d, z, t }
        }
        Drag::Move { x: x0, start, end } => {
            let raw = (x - x0) / a.tl.z;
            let pts = snap_list(a);
            let tol = 8. / a.tl.z;
            a.tl.guide = None;
            let mut dt = raw;
            if a.snap {
                let s = edit::snap_to(start + raw, &pts, tol);
                let e = edit::snap_to(end + raw, &pts, tol);
                match (s, e) {
                    (Some(s), _) => {
                        dt = s - start;
                        a.tl.guide = Some(s);
                    }
                    (None, Some(e)) => {
                        dt = e - end;
                        a.tl.guide = Some(e);
                    }
                    _ => {}
                }
            }
            let ids = a.sel.clone();
            a.live_from_base(|p, path| {
                let fr = p.frame();
                let v = edit::layers_mut(p, path);
                let min = v.iter().filter(|l| ids.contains(&l.id)).map(|l| l.start).fold(f64::MAX, f64::min);
                let dt = ((dt.max(-min)) / fr).round() * fr;
                for l in v.iter_mut().filter(|l| ids.contains(&l.id) && !l.locked) {
                    l.start += dt;
                    l.end += dt;
                }
            });
            Drag::Move { x: x0, start, end }
        }
        Drag::TrimL { x: x0, t } | Drag::TrimR { x: x0, t } => {
            let left = matches!(d, Drag::TrimL { .. });
            let pts = snap_list(a);
            let raw = t + (x - x0) / a.tl.z;
            let s = if a.snap { edit::snap_to(raw, &pts, 8. / a.tl.z) } else { None };
            a.tl.guide = s;
            let to = s.unwrap_or(raw);
            if let Some(id) = a.primary() {
                a.live_from_base(|p, path| trim(p, path, id, left, to));
            }
            if left {
                Drag::TrimL { x: x0, t }
            } else {
                Drag::TrimR { x: x0, t }
            }
        }
        Drag::Key { t, x: x0, .. } => {
            let id = a.primary().unwrap_or(0);
            let ls = a.layer().map_or(0., |l| l.start);
            let raw = t + (x - x0) / a.tl.z;
            let ph = a.local() - ls;
            let to = if a.snap && (raw - ph).abs() < 7. / a.tl.z { ph } else { raw };
            let mut cur = t;
            a.live_from_base(|p, path| {
                let to = p.snap(to);
                if let Some(l) = edit::find_mut(edit::layers_mut(p, path), id) {
                    let to = to.clamp(0., l.dur());
                    cur = to;
                    l.each_prop_mut(&mut |_, q| {
                        if let Some(i) = q.key_at(t) {
                            let k = q.keys.remove(i);
                            q.keys.retain(|o| (o.t - to).abs() > anim::KEY_EPS);
                            let at = q.keys.partition_point(|o| o.t < to);
                            q.keys.insert(at, Key { t: to, ..k });
                        }
                    });
                }
            });
            Drag::Key { t, x: x0, cur }
        }
        Drag::Order { id } => {
            let n = a.scene().layers.len();
            let i = (((y - RULER + a.tl.scroll[1]) / a.tl.row()).floor().max(0.) as usize).min(n.saturating_sub(1));
            let cur = a.scene().layers.iter().position(|l| l.id == id);
            if cur.is_some_and(|c| c != i) {
                a.live(|p, path| edit::reorder(edit::layers_mut(p, path), id, i));
            }
            Drag::Order { id }
        }
    };
    a.tl.drag = Some(next);
    "grabbing"
}

fn snap_list(a: &App) -> Vec<f64> {
    edit::snap_points(&a.doc, a.scene().layers, &a.sel, a.local())
}

/// Recorte con límites del medio: no permite estirar más allá del archivo.
pub fn trim(p: &mut Project, path: &[Id], id: Id, left: bool, to: f64) {
    let to = p.snap(to).max(0.);
    let fr = p.frame();
    let media = edit::find(edit::comp(p, path).layers, id).and_then(|l| l.media());
    let md = p.media_dur(media);
    if let Some(l) = edit::find_mut(edit::layers_mut(p, path), id) {
        let free = md <= 0. || l.clip.looped || l.clip.remap.animated();
        if left {
            let mut to = to.min(l.end - fr);
            if !free && !l.clip.reverse {
                to = to.max(l.start - l.clip.start / l.clip.speed);
            }
            edit::trim_start(l, to);
        } else {
            let mut to = to.max(l.start + fr);
            if !free && !l.clip.reverse {
                to = to.min(l.start + (md - l.clip.start).max(0.) / l.clip.speed).max(l.start + fr);
            }
            edit::trim_end(l, to);
        }
    }
}

fn up(e: &PointerEvent, cancel: bool) {
    let multi = e.shift_key() || e.ctrl_key() || e.meta_key();
    app(|a| {
        a.tl.ptrs.retain(|p| p.0 != e.pointer_id());
        a.tl.guide = None;
        a.dirty.timeline = true;
        let Some(d) = a.tl.drag.take() else { return };
        if cancel {
            a.cancel();
            return;
        }
        match d {
            Drag::Pending { hit: h, .. } => match h {
                Hit::Eye(id) => {
                    a.edit(|p, path| {
                        if let Some(l) = edit::find_mut(edit::layers_mut(p, path), id) {
                            l.hidden = !l.hidden;
                        }
                    });
                }
                Hit::Head(id) | Hit::Body(id) | Hit::Left(id) | Hit::Right(id) => {
                    // Tocar una capa ya seleccionada no la deselecciona: evita perder el panel.
                    a.select(Some(id), multi)
                }
                Hit::Key(id, t) => {
                    let s = edit::find(a.scene().layers, id).map_or(0., |l| l.start);
                    let off = edit::offset(&a.doc, &a.path);
                    a.seek(s + t + off);
                }
                Hit::Empty => a.select(None, false),
                Hit::Ruler => {}
            },
            Drag::Pinch { .. } => a.tl.drag = a.tl.ptrs.first().map(|p| Drag::Pan { x: p.1, y: p.2, s: a.tl.scroll }),
            Drag::Key { cur, .. } => {
                a.commit();
                let s = a.layer().map_or(0., |l| l.start);
                let off = edit::offset(&a.doc, &a.path);
                a.seek(s + cur + off);
            }
            Drag::Move { .. } | Drag::TrimL { .. } | Drag::TrimR { .. } | Drag::Order { .. } => {
                a.commit();
                a.dirty.panel = true;
            }
            _ => {}
        }
    });
}

// ----------------------------------------------------------------- dibujo

pub fn kind_color(l: &Layer) -> [f64; 4] {
    let h = |r: u32| [(r >> 16 & 255) as f64 / 255., (r >> 8 & 255) as f64 / 255., (r & 255) as f64 / 255., 1.];
    h(match &l.kind {
        _ if l.tag > 0 => [0xff6a3d, 0xffc247, 0x6fd08c, 0x4fb7e8, 0x8f8bff, 0xe07bd0][(l.tag as usize - 1) % 6],
        Kind::Text(_) => 0xd9a441,
        Kind::Group(_) => 0x8f8bff,
        Kind::Audio { .. } => 0x3fa796,
        Kind::Null => 0x7a7590,
        Kind::Camera(_) => 0x5f8fd6,
        _ if l.fill.kind == FillKind::Media => 0xb4587f,
        _ if l.fill.kind == FillKind::Backdrop => 0x8c8f5a,
        _ => 0xc9653f,
    })
}

pub fn clock(ms: f64, fps: f64) -> String {
    let f = (ms / 1000. * fps + 0.01).floor().max(0.);
    let s = (f / fps + 1e-6).floor();
    format!("{:02}:{:02}:{:02}", (s / 60.).floor(), s % 60., (f - (s * fps).ceil()).max(0.))
}

fn round_rect(c: &Ctx, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.).min(h / 2.).max(0.);
    c.begin_path();
    c.move_to(x + r, y);
    let _ = c.arc_to(x + w, y, x + w, y + h, r);
    let _ = c.arc_to(x + w, y + h, x, y + h, r);
    let _ = c.arc_to(x, y + h, x, y, r);
    let _ = c.arc_to(x, y, x + w, y, r);
    c.close_path();
}

pub fn draw(a: &mut App) {
    let (Some(cv), Some(c)) = (a.tl.canvas.clone(), a.tl.ctx.clone()) else { return };
    let (w, h) = (cv.client_width() as f64, cv.client_height() as f64);
    if w < 2. || h < 2. {
        return;
    }
    let dpr = win().device_pixel_ratio().clamp(1., 3.);
    let (pw, ph) = ((w * dpr).round() as u32, (h * dpr).round() as u32);
    if cv.width() != pw || cv.height() != ph {
        cv.set_width(pw);
        cv.set_height(ph);
    }
    let first = a.tl.w == 0.;
    (a.tl.w, a.tl.h) = (w, h);
    let dur = a.dur();
    if first && dur > 0. {
        a.tl.fit(dur.max(4000.));
    }
    let now_t = a.local();
    if a.playing && a.tl.drag.is_none() {
        let x = a.tl.x(now_t);
        if x > w * 0.92 || x < a.tl.head() {
            a.tl.scroll[0] = now_t - 30. / a.tl.z;
        }
    }
    let n = a.scene().layers.len();
    a.tl.clamp(n, dur);
    let tl = &a.tl;
    let _ = c.set_transform(dpr, 0., 0., dpr, 0., 0.);
    c.set_fill_style_str("#16131d");
    c.fill_rect(0., 0., w, h);
    let (head, row) = (tl.head(), tl.row());
    c.set_text_baseline("middle");

    // Rejilla vertical alineada con la regla.
    let steps = [
        a.doc.frame(), a.doc.frame() * 5., 250., 500., 1000., 2000., 5000., 10_000., 30_000., 60_000., 300_000., 600_000.,
    ];
    let step = steps.into_iter().find(|s| s * tl.z >= 64.).unwrap_or(1_800_000.);
    let t0 = (tl.scroll[0] / step).floor() * step;
    c.set_stroke_style_str("#231f2e");
    c.set_line_width(1.);
    c.begin_path();
    let mut t = t0;
    while tl.x(t) < w {
        let x = tl.x(t).round() + 0.5;
        if x > head {
            c.move_to(x, RULER);
            c.line_to(x, h);
        }
        t += step;
    }
    c.stroke();

    c.save();
    c.begin_path();
    c.rect(0., RULER, w, h - RULER);
    c.clip();
    let s = a.scene();
    let parents: HashSet<Id> = a.layer().and_then(|l| l.parent).into_iter().collect();
    for (i, l) in s.layers.iter().enumerate() {
        let y = RULER + i as f64 * row - tl.scroll[1];
        if y + row < RULER || y > h {
            continue;
        }
        let sel = a.sel.contains(&l.id);
        let col = kind_color(l);
        if sel {
            c.set_fill_style_str("#221d30");
            c.fill_rect(head, y, w, row);
        }
        let (x0, x1) = (tl.x(l.start), tl.x(l.end));
        let bw = x1.min(w + 8.) - x0.max(head - 8.);
        c.save();
        c.begin_path();
        c.rect(head, y, w - head, row);
        c.clip();
        if bw > 0. {
            let (by, bh) = (y + 3., row - 6.);
            c.set_global_alpha(if l.hidden { 0.35 } else { 1. });
            round_rect(&c, x0, by, (x1 - x0).max(2.), bh, 6.);
            let k = if sel { 0.78 } else { 0.5 };
            c.set_fill_style_str(&css(&[col[0] * k, col[1] * k, col[2] * k, 1.]));
            c.fill();
            c.save();
            c.clip();
            strip(a, &c, l, x0, x1, by, bh, w, head);
            c.restore();
            if sel {
                round_rect(&c, x0 + 1., by + 1., (x1 - x0 - 2.).max(2.), bh - 2., 5.);
                c.set_stroke_style_str("#ffffff");
                c.set_line_width(1.6);
                c.stroke();
            }
            let label_x = x0.max(head) + 9.;
            if x1 - label_x > 34. {
                c.save();
                c.begin_path();
                c.rect(label_x, by, x1 - label_x - 6., bh);
                c.clip();
                c.set_font("600 11px Inter, system-ui, sans-serif");
                c.set_fill_style_str("rgba(0,0,0,.45)");
                let ty = if sel { by + bh * 0.37 } else { by + bh / 2. };
                let _ = c.fill_text(&l.name, label_x + 0.5, ty + 1.);
                c.set_fill_style_str("#fff");
                let _ = c.fill_text(&l.name, label_x, ty);
                c.restore();
            }
            let keys = l.key_times(None);
            let ky = if sel { by + bh * 0.76 } else { by + bh - 4. };
            let r = if sel { 4.5 } else { 2. };
            for k in keys {
                let x = tl.x(l.start + k);
                if x < head - 6. || x > w + 6. {
                    continue;
                }
                let on = sel && (l.start + k - now_t).abs() < anim::KEY_EPS;
                c.begin_path();
                c.move_to(x, ky - r);
                c.line_to(x + r, ky);
                c.line_to(x, ky + r);
                c.line_to(x - r, ky);
                c.close_path();
                c.set_fill_style_str(if on { "#fff" } else { "#ffc247" });
                c.fill();
            }
            if sel && !l.locked {
                for (x, d) in [(x0, -1.), (x1, 1.)] {
                    round_rect(&c, if d < 0. { x - 9. } else { x }, by + 2., 9., bh - 4., 3.);
                    c.set_fill_style_str("#fff");
                    c.fill();
                    c.set_fill_style_str("#16131d");
                    c.fill_rect(x + d * 5. - 0.75, by + bh / 2. - 5., 1.5, 10.);
                }
            }
            c.set_global_alpha(1.);
        }
        c.restore();

        // Cabecera fija.
        c.set_fill_style_str(if sel { "#2c2640" } else if parents.contains(&l.id) { "#26213a" } else { "#1b1724" });
        c.fill_rect(0., y, head, row - 1.);
        c.set_fill_style_str(&css(&col));
        c.fill_rect(0., y + 4., 3., row - 9.);
        let mid = y + row / 2.;
        c.set_stroke_style_str(if l.hidden { "#5d576e" } else { "#c9c3da" });
        c.set_line_width(1.5);
        c.begin_path();
        let _ = c.ellipse(17., mid, 6.5, 4., 0., 0., std::f64::consts::TAU);
        c.stroke();
        c.begin_path();
        if l.hidden {
            c.move_to(11., mid + 5.);
            c.line_to(23., mid - 5.);
        } else {
            let _ = c.arc(17., mid, 1.6, 0., std::f64::consts::TAU);
        }
        c.stroke();
        c.save();
        c.begin_path();
        c.rect(30., y, head - 34., row);
        c.clip();
        c.set_font("500 11.5px Inter, system-ui, sans-serif");
        c.set_fill_style_str(if sel { "#fff" } else { "#b9b3ca" });
        let mut marks = String::new();
        if l.locked {
            marks += "🔒 ";
        }
        if l.parent.is_some() {
            marks += "↳ ";
        }
        if l.clip_below {
            marks += "⤓ ";
        }
        let _ = c.fill_text(&format!("{marks}{}", l.name), 31., mid);
        c.restore();
    }
    c.restore();

    if n == 0 {
        c.set_font("500 13px Inter, system-ui, sans-serif");
        c.set_fill_style_str("#8d86a3");
        c.set_text_align("center");
        let _ = c.fill_text("Pulsa + para añadir la primera capa", w / 2., (h + RULER) / 2.);
        c.set_text_align("left");
    }

    // Regla y fotogramas en caché.
    c.set_fill_style_str("#1b1724");
    c.fill_rect(0., 0., w, RULER);
    c.save();
    c.begin_path();
    c.rect(head, 0., w - head, h);
    c.clip();
    c.set_font("500 10px Inter, system-ui, sans-serif");
    c.set_fill_style_str("#8d86a3");
    c.set_stroke_style_str("#4a445c");
    c.begin_path();
    let mut t = t0;
    while tl.x(t) < w {
        let x = tl.x(t);
        let lab = if step < 1000. { format!("{:.2}", t / 1000.) } else { format!("{}:{:02}", (t / 60000.).floor(), (t / 1000.).round() % 60.) };
        let _ = c.fill_text(&lab, x + 4., 10.);
        for k in 0..5 {
            let q = x + step * tl.z * k as f64 / 5.;
            c.move_to(q, RULER - if k == 0 { 11. } else { 5. });
            c.line_to(q, RULER - 2.);
        }
        t += step;
    }
    c.stroke();
    if a.has_cache() {
        let off = edit::offset(&a.doc, &a.path);
        let fr = a.doc.frame();
        c.set_fill_style_str("#6fd08c");
        let last = (dur / fr) as i64;
        let skip = ((1.5 / tl.z / fr).ceil() as i64).max(1);
        let base = (off / fr).round() as i64;
        for f in (0..last).step_by(skip as usize) {
            let x = tl.x(f as f64 * fr);
            if x > head - 2. && x < w && a.cached(base + f) {
                c.fill_rect(x, RULER - 2., (fr * tl.z * skip as f64).max(1.) + 0.5, 2.);
            }
        }
    }
    if a.path.is_empty() {
        for m in &a.doc.marks {
            let x = tl.x(*m);
            c.set_fill_style_str("#8f8bff");
            c.begin_path();
            c.move_to(x - 4., 14.);
            c.line_to(x + 4., 14.);
            c.line_to(x + 4., 23.);
            c.line_to(x, 19.);
            c.line_to(x - 4., 23.);
            c.fill();
        }
    }
    if let Some(g) = tl.guide {
        c.set_stroke_style_str("#8f8bff");
        c.begin_path();
        c.move_to(tl.x(g), RULER);
        c.line_to(tl.x(g), h);
        c.stroke();
    }
    // Cabezal.
    let x = tl.x(now_t);
    c.set_fill_style_str("#ff6a3d");
    c.fill_rect(x - 0.75, 12., 1.5, h);
    round_rect(&c, x - 6., 4., 12., 15., 4.);
    c.fill();
    c.restore();
    c.set_fill_style_str("#1b1724");
    c.fill_rect(0., 0., head, RULER - 1.);
    c.set_font("600 11.5px 'JetBrains Mono', ui-monospace, monospace");
    c.set_fill_style_str("#f4f1ff");
    let _ = c.fill_text(&clock(now_t, a.doc.fps), 9., RULER / 2.);
}

/// Onda de audio o tira de miniaturas dentro del clip.
#[allow(clippy::too_many_arguments)]
fn strip(a: &App, c: &Ctx, l: &Layer, x0: f64, x1: f64, y: f64, h: f64, w: f64, head: f64) {
    let Some(id) = l.media() else { return };
    let tl = &a.tl;
    let md = a.doc.media_dur(Some(id));
    let (from, to) = (x0.max(head), x1.min(w));
    let at = |x: f64| l.clip.media_time(tl.t(x) - l.start, l.dur(), md);
    if let Some(th) = a.bank.thumbs.get(&id).filter(|t| !t.is_empty()) {
        let b = &th[0].1;
        let tw = (b.width() as f64 * h / b.height().max(1) as f64).max(12.);
        let mut x = x0 + ((from - x0) / tw).floor().max(0.) * tw;
        c.set_global_alpha(if l.hidden { 0.2 } else { 0.72 });
        while x < to {
            let m = at(x + tw / 2.);
            if let Some(t) = th.iter().min_by(|p, q| (p.0 - m).abs().total_cmp(&(q.0 - m).abs())) {
                let _ = c.draw_image_with_image_bitmap_and_dw_and_dh(&t.1, x, y, tw, h);
            }
            x += tw;
        }
        c.set_global_alpha(1.);
    } else if let Some(p) = a.audio.peaks.get(&id) {
        c.set_fill_style_str("rgba(255,255,255,.55)");
        c.begin_path();
        let mut x = from;
        while x < to {
            let i = (at(x) / 1000. * crate::audio::PEAKS_PER_S) as usize;
            let v = p.get(i).copied().unwrap_or(0) as f64 / 255. * l.clip.gain(tl.t(x) - l.start, l.dur()).min(1.5);
            let k = (v * h * 0.9).clamp(1., h);
            c.rect(x, y + (h - k) / 2., 1.5, k);
            x += 2.;
        }
        c.fill();
    }
}
