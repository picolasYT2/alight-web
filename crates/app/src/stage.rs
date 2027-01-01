//! Manipulación directa sobre el lienzo: mover, escalar, rotar, pivote,
//! puntos de efectos y degradados, nodos vectoriales, pluma y dibujo libre.

use crate::dom::*;
use crate::state::*;
use crate::ui;
use std::cell::RefCell;
use vaiven_core::edit;
use vaiven_core::path::{smooth_stroke, Contour, Node, Path};
use vaiven_core::*;
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d as Ctx, PointerEvent};

type P = [f64; 2];

#[derive(Clone, Debug)]
enum Grab {
    Move { p: P, pos: [f64; 4] },
    Scale { c: P, d0: P, s: [f64; 4], corner: P, side: bool },
    Rotate { c: P, a0: f64, r: f64 },
    Pivot,
    /// Punto de una propiedad en coordenadas locales; `frac` = fracción del tamaño.
    Point { prop: String, frac: bool, base: P },
    Node { c: usize, n: usize, part: u8 },
    View { p: P, pan: P },
    Pinch { d: f64, a: f64, m: P, s: [f64; 4], r: f64, pos: [f64; 4], view: Option<(f64, P)> },
    Free,
    PenHandle,
    Tap { p: P, hit: Option<Id> },
}

#[derive(Default)]
struct Stage {
    ptrs: Vec<(i32, P)>,
    grab: Option<Grab>,
    ink: Vec<P>,
    pen: Contour,
    guides: Vec<(bool, f64)>,
}
thread_local!(static ST: RefCell<Stage> = RefCell::new(Stage::default()));

/// Transformación composición → píxeles CSS del escenario.
#[derive(Clone, Copy)]
struct View {
    k: f64,
    o: P,
}
fn view(a: &App) -> View {
    let u = a.ui.as_ref();
    let (sz, or) = u.map_or(([1.; 2], [0.; 2]), |u| (u.stage_size.get(), u.stage_origin.get()));
    View { k: sz[0] / a.scene().w.max(1.), o: or }
}
impl View {
    fn to(&self, p: P) -> P {
        [p[0] * self.k + self.o[0], p[1] * self.k + self.o[1]]
    }
    fn from(&self, p: P) -> P {
        [(p[0] - self.o[0]) / self.k, (p[1] - self.o[1]) / self.k]
    }
}

fn matrix(a: &App, l: &Layer) -> Mat4 {
    let s = a.scene();
    let t = a.local();
    s.view(t).mul(&s.world(l, t))
}
/// Matriz del espacio donde vive la posición de la capa (padre o composición).
fn parent_matrix(a: &App, l: &Layer) -> Mat4 {
    let s = a.scene();
    let t = a.local();
    let w = l.parent.and_then(|p| edit::find(s.layers, p)).map(|p| s.world(p, t)).unwrap_or_default();
    s.view(t).mul(&w)
}
fn size(a: &mut App, l: &Layer) -> P {
    let t = a.local() - l.start;
    match l.kind {
        Kind::Null | Kind::Camera(_) => [110., 110.],
        _ => a.bank.ras.measure(l, t),
    }
}

fn pick(a: &mut App, p: P) -> Option<Id> {
    let t = a.local();
    let ls = a.scene().layers.to_vec();
    for l in ls.iter().filter(|l| !l.hidden && !l.locked && l.active(t)) {
        if matches!(l.kind, Kind::Audio { .. } | Kind::Camera(_)) || l.fill.kind == FillKind::Backdrop {
            continue;
        }
        let s = size(a, l);
        let m = matrix(a, l);
        let tol = 6. / view(a).k;
        if let Some(q) = m.unproject(p[0], p[1]) {
            let e = tol / 1f64.max(l.tf.scale.at(t - l.start)[0].abs());
            if q[0].abs() <= s[0] / 2. + e && q[1].abs() <= s[1] / 2. + e {
                return Some(l.id);
            }
        }
    }
    None
}

/// Puntos editables de la capa según la pestaña abierta.
fn points(a: &App, l: &Layer) -> Vec<(String, bool)> {
    let mut v = vec![];
    if a.tab == "fill" && matches!(l.fill.kind, FillKind::Linear | FillKind::Radial | FillKind::Sweep) {
        v.push(("fill.g0".into(), true));
        v.push(("fill.g1".into(), true));
    }
    if a.tab == "fx" {
        for e in l.effects.iter().filter(|e| e.on) {
            if let Some(d) = fx::get(&e.kind) {
                for p in d.params.iter().filter(|p| p.kind == fx::PKind::Point && p.id != "vel" && p.id != "flow") {
                    v.push((format!("fx.{}.{}", e.id, p.id), false));
                }
            }
        }
    }
    v
}

fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

struct Frame {
    pts: [P; 4],
    rot: P,
    pivot: P,
    center: P,
}
fn frame(a: &mut App, l: &Layer) -> Option<Frame> {
    let s = size(a, l);
    let m = matrix(a, l);
    let v = view(a);
    let (x, y) = (s[0] / 2., s[1] / 2.);
    let pr = |p: P| m.project(p[0], p[1]).map(|q| v.to(q));
    let pts = [pr([-x, -y])?, pr([x, -y])?, pr([x, y])?, pr([-x, y])?];
    let pv = l.tf.pivot.at(a.local() - l.start);
    let pivot = pr([pv[0], pv[1]])?;
    let center = pr([0., 0.])?;
    let top = [(pts[0][0] + pts[1][0]) / 2., (pts[0][1] + pts[1][1]) / 2.];
    let bot = [(pts[2][0] + pts[3][0]) / 2., (pts[2][1] + pts[3][1]) / 2.];
    let d = dist(top, bot).max(1e-3);
    let u = [(top[0] - bot[0]) / d, (top[1] - bot[1]) / d];
    Some(Frame { pts, rot: [top[0] + u[0] * 28., top[1] + u[1] * 28.], pivot, center })
}

pub fn mount(c: &El) {
    let (c1, c2) = (c.clone(), c.clone());
    let xy = |c: &El, e: &PointerEvent| {
        let r = c.rect();
        [e.client_x() as f64 - r[0], e.client_y() as f64 - r[1]]
    };
    let _ = c
        .clone()
        .pointer("pointerdown", move |e| {
            let _ = c1.0.set_pointer_capture(e.pointer_id());
            let p = xy(&c1, &e);
            app(|a| down(a, &e, p));
        })
        .pointer("pointermove", move |e| {
            let p = xy(&c2, &e);
            app(|a| mv(a, &e, p));
        })
        .pointer("pointerup", |e| app(|a| up(a, &e, false)))
        .pointer("pointercancel", |e| app(|a| up(a, &e, true)))
        .on("contextmenu", |e| e.prevent_default())
        .on("dblclick", |_| {
            app(|a| {
                let k = a.layer().map(|l| (l.id, matches!(l.kind, Kind::Group(_)), matches!(l.kind, Kind::Text(_)), matches!(l.kind, Kind::Path { .. })));
                match k {
                    Some((id, true, ..)) => a.enter(id),
                    Some((_, _, true, _)) => {
                        a.tab = "text".into();
                        a.dirty.panel = true;
                    }
                    Some((.., true)) => set_tool(a, Tool::Nodes),
                    _ => {}
                }
            })
        });
    let c3 = c.clone();
    listen_active(&c.0, "wheel", move |e| {
        e.prevent_default();
        let w: web_sys::WheelEvent = e.unchecked_into();
        let r = c3.rect();
        let p = [w.client_x() as f64 - r[0], w.client_y() as f64 - r[1]];
        app(|a| {
            if w.ctrl_key() || w.meta_key() {
                zoom(a, (-w.delta_y() * 0.004).exp(), p);
            } else {
                a.pan[0] -= w.delta_x();
                a.pan[1] -= w.delta_y();
            }
            ui::place_stage(a);
        });
    });
}

fn zoom(a: &mut App, k: f64, p: P) {
    let q = view(a).from(p);
    a.zoom = (a.zoom * k).clamp(0.25, 12.);
    ui::place_stage(a);
    let r = view(a).to(q);
    a.pan[0] += p[0] - r[0];
    a.pan[1] += p[1] - r[1];
}

pub fn set_tool(a: &mut App, t: Tool) {
    finish_pen(a);
    a.tool = t;
    a.redraw(true);
}

fn down(a: &mut App, e: &PointerEvent, p: P) {
    let n = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.ptrs.retain(|q| q.0 != e.pointer_id());
        s.ptrs.push((e.pointer_id(), p));
        s.ptrs.len()
    });
    let v = view(a);
    let c = v.from(p);
    if n == 2 {
        a.cancel();
        let (p, q) = ST.with(|s| {
            let mut s = s.borrow_mut();
            s.ink.clear();
            (s.ptrs[0].1, s.ptrs[1].1)
        });
        let m = [(p[0] + q[0]) / 2., (p[1] + q[1]) / 2.];
        let t = a.lt();
        let g = match a.layer().filter(|l| !l.locked && a.tool == Tool::Select) {
            Some(l) => Grab::Pinch {
                d: dist(p, q).max(10.),
                a: (q[1] - p[1]).atan2(q[0] - p[0]),
                m,
                s: l.tf.scale.at(t),
                r: l.tf.rot.at(t)[2],
                pos: l.tf.pos.at(t),
                view: None,
            },
            None => Grab::Pinch { d: dist(p, q).max(10.), a: 0., m, s: [0.; 4], r: 0., pos: [0.; 4], view: Some((a.zoom, a.pan)) },
        };
        ST.with(|s| s.borrow_mut().grab = Some(g));
        return;
    }
    if n > 2 {
        return;
    }
    let g = if e.button() == 1 {
        Grab::View { p, pan: a.pan }
    } else {
        match a.tool {
            Tool::Draw => {
                ST.with(|s| s.borrow_mut().ink = vec![c]);
                Grab::Free
            }
            Tool::Pen => {
                let closed = ST.with(|s| {
                    let mut s = s.borrow_mut();
                    let first = s.pen.nodes.first().map(|n| n.p);
                    if s.pen.nodes.len() > 1 && first.is_some_and(|f| dist(v.to(f), p) < 14.) {
                        s.pen.closed = true;
                        return true;
                    }
                    s.pen.nodes.push(Node { p: c, i: [0.; 2], o: [0.; 2] });
                    false
                });
                if closed {
                    finish_pen(a);
                    return;
                }
                Grab::PenHandle
            }
            _ => grab(a, p, c, e.pointer_type() == "touch"),
        }
    };
    ST.with(|s| s.borrow_mut().grab = Some(g));
    a.dirty.sync = true;
}

fn grab(a: &mut App, p: P, c: P, touch: bool) -> Grab {
    let r = if touch { 22. } else { 11. };
    if let Some(l) = a.layer().cloned().filter(|l| !l.locked && l.active(a.local())) {
        let t = a.local() - l.start;
        let (m, v) = (matrix(a, &l), view(a));
        if a.tool == Tool::Nodes {
            if let Kind::Path { contours, .. } = &l.kind {
                let mut best: Option<(f64, Grab)> = None;
                for (ci, ct) in contours.iter().enumerate() {
                    for (ni, n) in ct.nodes.iter().enumerate() {
                        for (part, o) in [(1u8, n.i), (2, n.o), (0, [0., 0.])] {
                            if part > 0 && o == [0., 0.] {
                                continue;
                            }
                            if let Some(q) = m.project(n.p[0] + o[0], n.p[1] + o[1]) {
                                let d = dist(v.to(q), p) - if part == 0 { 2. } else { 0. };
                                if d < r && best.as_ref().is_none_or(|b| d < b.0) {
                                    best = Some((d, Grab::Node { c: ci, n: ni, part }));
                                }
                            }
                        }
                    }
                }
                if let Some((_, g)) = best {
                    a.begin();
                    return g;
                }
            }
            return Grab::Tap { p, hit: None };
        }
        let s = size(a, &l);
        for (prop, frac) in points(a, &l) {
            let Some(q) = l.prop(&prop).map(|q| q.at(t)) else { continue };
            let corner = corner_base(&prop, s);
            let k = if frac { [q[0] * s[0], q[1] * s[1]] } else { [q[0] + corner[0], q[1] + corner[1]] };
            if m.project(k[0], k[1]).is_some_and(|q| dist(v.to(q), p) < r) {
                a.begin();
                return Grab::Point { prop, frac, base: corner };
            }
        }
        if let Some(f) = frame(a, &l) {
            if a.tab == "move" && dist(f.pivot, p) < r * 0.8 && dist(f.pivot, f.center) > 2. {
                a.begin();
                return Grab::Pivot;
            }
            let pc = v.from(f.pivot);
            if dist(f.rot, p) < r {
                a.begin();
                return Grab::Rotate { c: f.pivot, a0: (p[1] - f.pivot[1]).atan2(p[0] - f.pivot[0]), r: l.tf.rot.at(t)[2] };
            }
            for i in 0..4 {
                if dist(f.pts[i], p) < r {
                    a.begin();
                    let sg = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]][i];
                    return Grab::Scale { c: pc, d0: c, s: l.tf.scale.at(t), corner: sg, side: false };
                }
            }
            for i in 0..4 {
                let q = f.pts[(i + 1) % 4];
                let m = [(f.pts[i][0] + q[0]) / 2., (f.pts[i][1] + q[1]) / 2.];
                if dist(m, p) < r * 0.8 && dist(f.pts[i], q) > 50. {
                    a.begin();
                    let sg = [[0., -1.], [1., 0.], [0., 1.], [-1., 0.]][i];
                    return Grab::Scale { c: pc, d0: c, s: l.tf.scale.at(t), corner: sg, side: true };
                }
            }
        }
        // Dentro de la capa seleccionada se arrastra, aunque haya otra encima.
        if let Some(q) = m.unproject(c[0], c[1]) {
            if q[0].abs() <= s[0] / 2. && q[1].abs() <= s[1] / 2. && l.visual() || matches!(l.kind, Kind::Null) && q[0].hypot(q[1]) < 60. {
                return Grab::Tap { p, hit: Some(l.id) };
            }
        }
    }
    let h = pick(a, c);
    Grab::Tap { p, hit: h }
}

/// Las esquinas libres guardan desplazamientos relativos a cada esquina.
fn corner_base(prop: &str, s: P) -> P {
    if prop.starts_with("fx.") {
        let (x, y) = (s[0] / 2., s[1] / 2.);
        match prop.rsplit('.').next() {
            Some("c1") => return [-x, -y],
            Some("c2") => return [x, -y],
            Some("c3") => return [x, y],
            Some("c4") => return [-x, y],
            _ => {}
        }
    }
    [0., 0.]
}

fn mv(a: &mut App, e: &PointerEvent, p: P) {
    let (g, pts) = ST.with(|s| {
        let mut s = s.borrow_mut();
        if let Some(q) = s.ptrs.iter_mut().find(|q| q.0 == e.pointer_id()) {
            q.1 = p;
        }
        (s.grab.clone(), s.ptrs.clone())
    });
    let Some(g) = g else { return };
    let v = view(a);
    let c = v.from(p);
    let t = a.lt();
    a.dirty.sync = true;
    match g {
        Grab::Tap { p: p0, hit } => {
            if dist(p0, p) < 6. {
                return;
            }
            let g = match hit {
                Some(id) => {
                    if a.primary() != Some(id) {
                        a.select(Some(id), e.shift_key());
                    }
                    let t = a.lt();
                    let pos = a.layer().map_or([0.; 4], |l| l.tf.pos.at(t));
                    a.begin();
                    Grab::Move { p: v.from(p0), pos }
                }
                None => Grab::View { p: p0, pan: a.pan },
            };
            ST.with(|s| s.borrow_mut().grab = Some(g));
        }
        Grab::View { p: p0, pan } => {
            a.pan = [pan[0] + p[0] - p0[0], pan[1] + p[1] - p0[1]];
            ui::place_stage(a);
        }
        Grab::Move { p: p0, pos } => {
            let Some(l) = a.layer().cloned() else { return };
            let pm = parent_matrix(a, &l);
            let z = Mat4::translate(0., 0., pos[2]);
            let pm = pm.mul(&z);
            let (Some(q0), Some(q1)) = (pm.unproject(p0[0], p0[1]), pm.unproject(c[0], c[1])) else { return };
            let mut d = [q1[0] - q0[0], q1[1] - q0[1]];
            if e.shift_key() {
                if d[0].abs() > d[1].abs() {
                    d[1] = 0.
                } else {
                    d[0] = 0.
                }
            }
            let mut n = [pos[0] + d[0], pos[1] + d[1]];
            let mut guides = vec![];
            // Guías al centro y a los bordes de la composición.
            if a.snap && l.parent.is_none() && a.scene().camera(a.local()).is_none() {
                let s = size(a, &l);
                let sc = l.tf.scale.at(t);
                let (w, h) = (a.scene().w, a.scene().h);
                let tol = 7. / v.k;
                let half = [s[0] * sc[0].abs() / 2., s[1] * sc[1].abs() / 2.];
                for (i, full) in [(0, w), (1, h)] {
                    for (edge, off) in [(full / 2., 0.), (0., -half[i]), (full, half[i])] {
                        if (n[i] + off - edge).abs() < tol {
                            n[i] = edge - off;
                            guides.push((i == 0, edge));
                            break;
                        }
                    }
                }
            }
            ST.with(|s| s.borrow_mut().guides = guides);
            a.set_prop("tf.pos", |q| {
                q[0] = n[0];
                q[1] = n[1];
            });
        }
        Grab::Scale { c: ct, d0, s, corner, side } => {
            let Some(l) = a.layer() else { return };
            let r = a.scene().world(l, a.local());
            let ang = -r.0[1].atan2(r.0[0]);
            let un = |p: P| {
                let d = [p[0] - ct[0], p[1] - ct[1]];
                [d[0] * ang.cos() - d[1] * ang.sin(), d[0] * ang.sin() + d[1] * ang.cos()]
            };
            let (b, n) = (un(d0), un(c));
            let fx = if b[0].abs() > 1. { n[0] / b[0] } else { 1. };
            let fy = if b[1].abs() > 1. { n[1] / b[1] } else { 1. };
            let free = e.shift_key();
            a.set_prop("tf.scale", |q| {
                if side {
                    if corner[0] != 0. {
                        q[0] = s[0] * fx;
                    } else {
                        q[1] = s[1] * fy;
                    }
                } else if free {
                    q[0] = s[0] * fx;
                    q[1] = s[1] * fy;
                } else {
                    // Proyección sobre la diagonal: conserva la proporción.
                    let k = (n[0] * b[0] + n[1] * b[1]) / (b[0] * b[0] + b[1] * b[1]).max(1e-6);
                    q[0] = s[0] * k;
                    q[1] = s[1] * k;
                }
            });
        }
        Grab::Rotate { c: ct, a0, r } => {
            let mut d = ((p[1] - ct[1]).atan2(p[0] - ct[0]) - a0).to_degrees();
            // Camino corto respecto al valor actual: permite varias vueltas.
            let cur = a.layer().map_or(r, |l| l.tf.rot.at(t)[2]);
            d += ((cur - r - d) / 360.).round() * 360.;
            let mut n = r + d;
            let q = if e.shift_key() { 15. } else { 45. };
            if e.shift_key() || a.snap && (n / q - (n / q).round()).abs() * q < 2.5 {
                n = (n / q).round() * q;
            }
            a.set_prop("tf.rot", |v| v[2] = n);
        }
        Grab::Pivot => move_pivot(a, c),
        Grab::Point { prop, frac, base } => {
            let Some(l) = a.layer().cloned() else { return };
            let s = size(a, &l);
            if let Some(q) = matrix(a, &l).unproject(c[0], c[1]) {
                a.set_prop(&prop, |v| {
                    if frac {
                        v[0] = q[0] / s[0].max(1.);
                        v[1] = q[1] / s[1].max(1.);
                    } else {
                        v[0] = q[0] - base[0];
                        v[1] = q[1] - base[1];
                    }
                });
            }
        }
        Grab::Node { c: ci, n: ni, part } => {
            let Some(l) = a.layer().cloned() else { return };
            let Some(q) = matrix(a, &l).unproject(c[0], c[1]) else { return };
            let split = e.alt_key();
            a.live(|p, path| {
                let Some(Kind::Path { contours, .. }) = edit::find_mut(edit::layers_mut(p, path), l.id).map(|l| &mut l.kind) else { return };
                let Some(n) = contours.get_mut(ci).and_then(|c| c.nodes.get_mut(ni)) else { return };
                let d = [q[0] - n.p[0], q[1] - n.p[1]];
                match part {
                    0 => n.p = q,
                    1 => {
                        n.i = d;
                        if !split && n.o != [0., 0.] {
                            let k = n.o[0].hypot(n.o[1]) / d[0].hypot(d[1]).max(1e-6);
                            n.o = [-d[0] * k, -d[1] * k];
                        }
                    }
                    _ => {
                        n.o = d;
                        if !split && n.i != [0., 0.] {
                            let k = n.i[0].hypot(n.i[1]) / d[0].hypot(d[1]).max(1e-6);
                            n.i = [-d[0] * k, -d[1] * k];
                        }
                    }
                }
            });
        }
        Grab::Pinch { d, a: a0, m, s, r, pos, view } => {
            if pts.len() < 2 {
                return;
            }
            let (p, q) = (pts[0].1, pts[1].1);
            let k = dist(p, q) / d;
            let m1 = [(p[0] + q[0]) / 2., (p[1] + q[1]) / 2.];
            if let Some((z, pan)) = view {
                a.zoom = z;
                a.pan = pan;
                zoom(a, k, m);
                a.pan = [a.pan[0] + m1[0] - m[0], a.pan[1] + m1[1] - m[1]];
                ui::place_stage(a);
                return;
            }
            let da = ((q[1] - p[1]).atan2(q[0] - p[0]) - a0).to_degrees();
            let da = (da + 540.).rem_euclid(360.) - 180.;
            let dm = [(m1[0] - m[0]) / v.k, (m1[1] - m[1]) / v.k];
            let turn = if da.abs() < 4. { 0. } else { da };
            a.set_prop("tf.scale", |v| {
                v[0] = s[0] * k;
                v[1] = s[1] * k;
            });
            a.set_prop("tf.rot", |v| v[2] = r + turn);
            a.set_prop("tf.pos", |v| {
                v[0] = pos[0] + dm[0];
                v[1] = pos[1] + dm[1];
            });
        }
        Grab::Free => ST.with(|s| {
            let mut s = s.borrow_mut();
            if s.ink.last().is_none_or(|l| dist(*l, c) * v.k > 1.5) {
                s.ink.push(c);
            }
        }),
        Grab::PenHandle => ST.with(|s| {
            if let Some(n) = s.borrow_mut().pen.nodes.last_mut() {
                let d = [c[0] - n.p[0], c[1] - n.p[1]];
                if d[0].hypot(d[1]) * v.k > 5. {
                    n.o = d;
                    n.i = [-d[0], -d[1]];
                }
            }
        }),
    }
}

/// Mueve el pivote sin desplazar visualmente la capa.
fn move_pivot(a: &mut App, c: P) {
    let Some(l) = a.layer().cloned() else { return };
    let t = a.lt();
    let Some(q) = matrix(a, &l).unproject(c[0], c[1]) else { return };
    set_pivot(a, &l, t, q);
}
pub fn set_pivot(a: &mut App, l: &Layer, t: f64, q: P) {
    let old = l.tf.pivot.at(t);
    let m = l.tf.matrix(t);
    let p0 = m.apply(old[0], old[1], 0., 1.);
    let p1 = m.apply(q[0], q[1], 0., 1.);
    let d = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
    let id = l.id;
    a.live(|p, path| {
        if let Some(l) = edit::find_mut(edit::layers_mut(p, path), id) {
            l.tf.pivot.clear_keys(t);
            l.tf.pivot.v = [q[0], q[1], 0., 0.];
            // Compensa todos los fotogramas de posición por igual.
            for i in 0..3 {
                l.tf.pos.v[i] += d[i];
                for k in &mut l.tf.pos.keys {
                    k.v[i] += d[i];
                }
            }
        }
    });
}

fn up(a: &mut App, e: &PointerEvent, cancel: bool) {
    let g = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.ptrs.retain(|q| q.0 != e.pointer_id());
        s.guides.clear();
        s.grab.take()
    });
    a.dirty.sync = true;
    match g {
        Some(Grab::Tap { hit, .. }) if !cancel => {
            if a.tool != Tool::Nodes {
                let multi = e.shift_key() || e.ctrl_key() || e.meta_key();
                if hit != a.primary() || multi {
                    a.select(hit, multi);
                }
            }
        }
        Some(Grab::Free) if !cancel => {
            let ink = ST.with(|s| std::mem::take(&mut s.borrow_mut().ink));
            if ink.len() > 1 {
                add_ink(a, ink);
            }
        }
        Some(Grab::PenHandle) | None => {}
        Some(_) => {
            if cancel {
                a.cancel();
            } else {
                a.commit();
            }
            a.dirty.panel = true;
        }
    }
}

fn add_ink(a: &mut App, ink: Vec<P>) {
    let tol = 1.2 / view(a).k;
    let c = smooth_stroke(&ink, tol);
    // Continúa en la misma capa de dibujo si ya está seleccionada.
    let same = a.layer().filter(|l| l.name.starts_with("Dibujo") && matches!(l.kind, Kind::Path { .. })).cloned();
    if let Some(l) = same {
        let m = matrix(a, &l);
        let map = |p: P, n: &Node| -> Option<Node> {
            let q = m.unproject(p[0], p[1])?;
            let i = m.unproject(p[0] + n.i[0], p[1] + n.i[1])?;
            let o = m.unproject(p[0] + n.o[0], p[1] + n.o[1])?;
            Some(Node { p: q, i: [i[0] - q[0], i[1] - q[1]], o: [o[0] - q[0], o[1] - q[1]] })
        };
        let nodes = c.nodes.iter().filter_map(|n| map(n.p, n)).collect();
        a.edit_layer(|l| {
            if let Kind::Path { contours, .. } = &mut l.kind {
                contours.push(Contour { nodes, closed: false });
            }
        });
    } else {
        ui::add_path(a, vec![c], "Dibujo");
    }
}

/// Termina el trazado de la pluma y lo convierte en capa.
pub fn finish_pen(a: &mut App) {
    let c = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.grab = None;
        std::mem::take(&mut s.pen)
    });
    if c.nodes.len() > 1 {
        ui::add_path(a, vec![c], "Trazado");
        a.tool = Tool::Nodes;
        a.redraw(true);
    }
    a.dirty.sync = true;
}
pub fn pen_active() -> bool {
    ST.with(|s| !s.borrow().pen.nodes.is_empty())
}
/// Añade un nodo en el centro del tramo más largo.
pub fn add_node(a: &mut App) {
    a.edit_layer(|l| {
        let Kind::Path { contours, .. } = &mut l.kind else { return };
        let mut best = (0., 0, 0);
        for (ci, c) in contours.iter().enumerate() {
            let n = c.nodes.len();
            for i in 0..if c.closed { n } else { n.saturating_sub(1) } {
                let d = dist(c.nodes[i].p, c.nodes[(i + 1) % n].p);
                if d > best.0 {
                    best = (d, ci, i);
                }
            }
        }
        if best.0 > 0. {
            let c = &mut contours[best.1];
            let n = c.nodes.len();
            let (p, q) = (c.nodes[best.2], c.nodes[(best.2 + 1) % n]);
            // De Casteljau en t = 0.5: no altera la forma.
            let mid = |a: P, b: P| [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.];
            let (c1, c2) = ([p.p[0] + p.o[0], p.p[1] + p.o[1]], [q.p[0] + q.i[0], q.p[1] + q.i[1]]);
            let (x, y, z) = (mid(p.p, c1), mid(c1, c2), mid(c2, q.p));
            let (u, w) = (mid(x, y), mid(y, z));
            let m = mid(u, w);
            c.nodes[best.2].o = [x[0] - p.p[0], x[1] - p.p[1]];
            c.nodes[(best.2 + 1) % n].i = [z[0] - q.p[0], z[1] - q.p[1]];
            c.nodes.insert(best.2 + 1, Node { p: m, i: [u[0] - m[0], u[1] - m[1]], o: [w[0] - m[0], w[1] - m[1]] });
        }
    });
}

// ----------------------------------------------------------------- dibujo

fn dot(c: &Ctx, p: P, r: f64, fill: &str) {
    c.begin_path();
    let _ = c.arc(p[0], p[1], r, 0., std::f64::consts::TAU);
    c.set_fill_style_str(fill);
    c.fill();
    c.set_stroke_style_str("#16131d");
    c.set_line_width(1.5);
    c.stroke();
}
fn trace(c: &Ctx, pts: &[P], close: bool) {
    c.begin_path();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 {
            c.move_to(p[0], p[1]);
        } else {
            c.line_to(p[0], p[1]);
        }
    }
    if close {
        c.close_path();
    }
}
fn outline(c: &Ctx, col: &str, w: f64) {
    c.set_stroke_style_str("rgba(0,0,0,.55)");
    c.set_line_width(w + 2.);
    c.stroke();
    c.set_stroke_style_str(col);
    c.set_line_width(w);
    c.stroke();
}

pub fn draw(a: &mut App) {
    let Some((cv, c)) = a.ui.as_ref().map(|u| (u.overlay.clone(), u.overlay_ctx.clone())) else { return };
    let (w, h) = (cv.client_width() as f64, cv.client_height() as f64);
    let dpr = win().device_pixel_ratio().clamp(1., 3.);
    let (pw, ph) = ((w * dpr).round() as u32, (h * dpr).round() as u32);
    if cv.width() != pw || cv.height() != ph {
        cv.set_width(pw);
        cv.set_height(ph);
    }
    let _ = c.set_transform(dpr, 0., 0., dpr, 0., 0.);
    c.clear_rect(0., 0., w, h);
    if a.playing {
        return;
    }
    let v = view(a);
    ST.with(|s| {
        let s = s.borrow();
        for (vert, x) in &s.guides {
            let p = v.to([*x, *x]);
            if *vert {
                trace(&c, &[[p[0], 0.], [p[0], h]], false);
            } else {
                trace(&c, &[[0., p[1]], [w, p[1]]], false);
            }
            c.set_stroke_style_str("#8f8bff");
            c.set_line_width(1.);
            c.stroke();
        }
        if s.ink.len() > 1 {
            let p: Vec<P> = s.ink.iter().map(|p| v.to(*p)).collect();
            trace(&c, &p, false);
            outline(&c, "#ff6a3d", 2.5);
        }
        if !s.pen.nodes.is_empty() {
            let f: Vec<P> = Path::from_contours(std::slice::from_ref(&s.pen)).flatten(1.).into_iter().flat_map(|l| l.0).map(|p| v.to(p)).collect();
            trace(&c, &f, false);
            outline(&c, "#ff6a3d", 2.);
            for (i, n) in s.pen.nodes.iter().enumerate() {
                let p = v.to(n.p);
                if n.o != [0., 0.] {
                    let (q, r) = (v.to([n.p[0] + n.o[0], n.p[1] + n.o[1]]), v.to([n.p[0] + n.i[0], n.p[1] + n.i[1]]));
                    trace(&c, &[r, p, q], false);
                    outline(&c, "#8f8bff", 1.);
                    dot(&c, q, 3.5, "#8f8bff");
                    dot(&c, r, 3.5, "#8f8bff");
                }
                dot(&c, p, if i == 0 { 6. } else { 4.5 }, if i == 0 { "#ffc247" } else { "#fff" });
            }
        }
    });
    let t = a.local();
    let prim = a.primary();
    let sel: Vec<Layer> = a.scene().layers.iter().filter(|l| a.sel.contains(&l.id) && l.active(t)).cloned().collect();
    for l in &sel {
        if matches!(l.kind, Kind::Audio { .. } | Kind::Camera(_)) {
            continue;
        }
        let Some(f) = frame(a, l) else { continue };
        let main = prim == Some(l.id);
        if main && a.tool == Tool::Nodes {
            nodes(a, &c, l);
            continue;
        }
        trace(&c, &f.pts, true);
        outline(&c, if main { "#ffffff" } else { "#8f8bff" }, if main { 1.5 } else { 1. });
        if !main || l.locked || a.tool != Tool::Select {
            continue;
        }
        let top = [(f.pts[0][0] + f.pts[1][0]) / 2., (f.pts[0][1] + f.pts[1][1]) / 2.];
        trace(&c, &[top, f.rot], false);
        outline(&c, "#ffffff", 1.);
        dot(&c, f.rot, 6., "#ff6a3d");
        for i in 0..4 {
            let q = f.pts[(i + 1) % 4];
            if dist(f.pts[i], q) > 50. {
                dot(&c, [(f.pts[i][0] + q[0]) / 2., (f.pts[i][1] + q[1]) / 2.], 3.5, "#fff");
            }
        }
        for p in f.pts {
            dot(&c, p, 5.5, "#fff");
        }
        if a.tab == "move" {
            let p = f.pivot;
            trace(&c, &[[p[0] - 7., p[1]], [p[0] + 7., p[1]]], false);
            outline(&c, "#ffc247", 1.5);
            trace(&c, &[[p[0], p[1] - 7.], [p[0], p[1] + 7.]], false);
            outline(&c, "#ffc247", 1.5);
            motion_path(a, &c, l, v);
        }
        let s = size(a, l);
        let m = matrix(a, l);
        let pts: Vec<P> = points(a, l)
            .into_iter()
            .filter_map(|(k, frac)| {
                let q = l.prop(&k)?.at(t - l.start);
                let b = corner_base(&k, s);
                let q = if frac { [q[0] * s[0], q[1] * s[1]] } else { [q[0] + b[0], q[1] + b[1]] };
                m.project(q[0], q[1]).map(|q| v.to(q))
            })
            .collect();
        if a.tab == "fill" && pts.len() == 2 {
            trace(&c, &pts, false);
            outline(&c, "#8f8bff", 1.5);
        }
        for p in pts {
            dot(&c, p, 7., "#8f8bff");
        }
    }
}

/// Recorrido de la posición animada, con un punto por fotograma clave.
fn motion_path(a: &App, c: &Ctx, l: &Layer, v: View) {
    if l.tf.pos.keys.len() < 2 {
        return;
    }
    let m = parent_matrix(a, l);
    let ks = &l.tf.pos.keys;
    let (t0, t1) = (ks[0].t, ks[ks.len() - 1].t);
    let at = |t: f64| {
        let p = l.tf.pos.at(t);
        let q = m.apply(p[0], p[1], p[2], 1.);
        (q[3] > 1e-6).then(|| v.to([q[0] / q[3], q[1] / q[3]]))
    };
    let pts: Vec<P> = (0..=80).filter_map(|i| at(t0 + (t1 - t0) * i as f64 / 80.)).collect();
    trace(c, &pts, false);
    let _ = c.set_line_dash(&js_sys::Array::of2(&4.into(), &4.into()));
    c.set_stroke_style_str("#ffc247");
    c.set_line_width(1.2);
    c.stroke();
    let _ = c.set_line_dash(&js_sys::Array::new());
    for k in ks {
        if let Some(p) = at(k.t) {
            dot(c, p, 3.5, "#ffc247");
        }
    }
}

fn nodes(a: &App, c: &Ctx, l: &Layer) {
    let (m, v) = (matrix(a, l), view(a));
    let pr = |p: P| m.project(p[0], p[1]).map(|q| v.to(q));
    let Kind::Path { contours, .. } = &l.kind else { return };
    for (pts, _) in Path::from_contours(contours).flatten(0.5) {
        let q: Vec<P> = pts.into_iter().filter_map(pr).collect();
        trace(c, &q, false);
        outline(c, "#ff6a3d", 1.5);
    }
    for n in contours.iter().flat_map(|c| &c.nodes) {
        let Some(p) = pr(n.p) else { continue };
        for o in [n.i, n.o] {
            if o != [0., 0.] {
                if let Some(q) = pr([n.p[0] + o[0], n.p[1] + o[1]]) {
                    trace(c, &[p, q], false);
                    outline(c, "#8f8bff", 1.);
                    dot(c, q, 3.5, "#8f8bff");
                }
            }
        }
        dot(c, p, 5., "#fff");
    }
}
