//! Editor de curvas: Bézier con tiradores, ajustes preestablecidos y curvas físicas.

use crate::dom::*;
use crate::state::*;
use crate::ui::widgets::*;
use std::cell::Cell;
use std::rc::Rc;
use vaiven_core::*;
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d as Ctx, HtmlCanvasElement};

const PRESETS: [(&str, Ease); 12] = [
    ("Lineal", Ease::Linear),
    ("Suave", Ease::Bezier(0.42, 0., 0.58, 1.)),
    ("Acelerar", Ease::Bezier(0.6, 0., 0.9, 0.5)),
    ("Frenar", Ease::Bezier(0.1, 0.5, 0.4, 1.)),
    ("Enérgica", Ease::Bezier(0.85, 0., 0.15, 1.)),
    ("Latigazo", Ease::Bezier(0.05, 0.9, 0.1, 1.)),
    ("Anticipar", Ease::Bezier(0.5, -0.5, 0.7, 0.6)),
    ("Rebasar", Ease::Bezier(0.3, 0.5, 0.4, 1.5)),
    ("Rebotes", Ease::Bounce(3., 0.4)),
    ("Elástica", Ease::Elastic(3., 5.)),
    ("Escalones", Ease::Steps(5.)),
    ("Mantener", Ease::Hold),
];

fn cur(a: &App, path: &str) -> Option<(usize, Ease)> {
    let p = a.layer()?.prop(path)?;
    let i = p.segment(a.lt())?;
    Some((i, p.keys[i].e))
}
fn set(a: &mut App, path: &str, e: Ease, all: bool) {
    let Some((i, _)) = cur(a, path) else { return };
    let (Some(id), p) = (a.primary(), path.to_string()) else { return };
    a.live(|d, pa| {
        if let Some(q) = edit::find_mut(edit::layers_mut(d, pa), id).and_then(|l| l.prop_mut(&p)) {
            for (k, key) in q.keys.iter_mut().enumerate() {
                if all || k == i {
                    key.e = e;
                }
            }
        }
    });
}

fn plot(c: &Ctx, e: &Ease, w: f64, h: f64, m: f64, lo: f64, hi: f64) {
    let y = |v: f64| h - m - (v - lo) / (hi - lo) * (h - 2. * m);
    c.begin_path();
    for i in 0..=120 {
        let t = i as f64 / 120.;
        let (px, py) = (m + t * (w - 2. * m), y(e.eval(t)));
        if i == 0 {
            c.move_to(px, py)
        } else {
            c.line_to(px, py)
        }
    }
    c.stroke();
}
fn canvas(w: u32, h: u32, class: &str) -> (El, Ctx) {
    let e = el("canvas", class);
    let c = e.0.unchecked_ref::<HtmlCanvasElement>();
    c.set_width(w * 2);
    c.set_height(h * 2);
    let x: Ctx = c.get_context("2d").ok().flatten().expect("2d").unchecked_into();
    let _ = x.scale(2., 2.);
    (e, x)
}

const W: f64 = 280.;
const H: f64 = 210.;
const M: f64 = 16.;
const LO: f64 = -0.55;
const HI: f64 = 1.55;

pub fn editor(a: &mut App, path: &str) -> El {
    let (cv, c) = canvas(W as u32, H as u32, "curve");
    let path = path.to_string();
    let p1 = path.clone();
    let draw = move |a: &App| {
        let Some((_, e)) = cur(a, &p1) else { return };
        c.clear_rect(0., 0., W, H);
        let y = |v: f64| H - M - (v - LO) / (HI - LO) * (H - 2. * M);
        let x = |v: f64| M + v * (W - 2. * M);
        c.set_fill_style_str("#16131d");
        c.fill_rect(0., 0., W, H);
        c.set_stroke_style_str("#2f2940");
        c.set_line_width(1.);
        for v in [0., 0.5, 1.] {
            c.begin_path();
            c.move_to(M, y(v));
            c.line_to(W - M, y(v));
            c.move_to(x(v), M);
            c.line_to(x(v), H - M);
            c.stroke();
        }
        if let Ease::Bezier(x1, y1, x2, y2) = e {
            c.set_stroke_style_str("#8f8bff");
            c.set_line_width(1.5);
            c.begin_path();
            c.move_to(x(0.), y(0.));
            c.line_to(x(x1), y(y1));
            c.move_to(x(1.), y(1.));
            c.line_to(x(x2), y(y2));
            c.stroke();
        }
        c.set_stroke_style_str("#ff6a3d");
        c.set_line_width(2.5);
        plot(&c, &e, W, H, M, LO, HI);
        if let Ease::Bezier(x1, y1, x2, y2) = e {
            for (px, py) in [(x1, y1), (x2, y2)] {
                c.begin_path();
                let _ = c.arc(x(px), y(py), 7., 0., std::f64::consts::TAU);
                c.set_fill_style_str("#8f8bff");
                c.fill();
            }
        }
        // Posición actual dentro del tramo.
        if let Some(p) = a.layer().and_then(|l| l.prop(&p1)) {
            if let Some(i) = p.segment(a.lt()) {
                let u = ((a.lt() - p.keys[i].t) / (p.keys[i + 1].t - p.keys[i].t).max(1e-6)).clamp(0., 1.);
                c.begin_path();
                let _ = c.arc(x(u), y(e.eval(u)), 4.5, 0., std::f64::consts::TAU);
                c.set_fill_style_str("#fff");
                c.fill();
            }
        }
    };
    draw(a);
    a.binds.push(Box::new(draw));
    let hold: Rc<Cell<Option<u8>>> = Rc::default();
    let (h1, h2, h3) = (hold.clone(), hold.clone(), hold);
    let (c1, c2, p1, p2) = (cv.clone(), cv.clone(), path.clone(), path.clone());
    let at = |e: &El, ev: &web_sys::PointerEvent| {
        let r = e.rect();
        let x = (ev.client_x() as f64 - r[0]) / r[2] * W;
        let y = (ev.client_y() as f64 - r[1]) / r[3] * H;
        ((x - M) / (W - 2. * M), LO + (H - M - y) / (H - 2. * M) * (HI - LO))
    };
    let cv = cv
        .pointer("pointerdown", move |ev| {
            let _ = c1.0.set_pointer_capture(ev.pointer_id());
            let (x, y) = at(&c1, &ev);
            app(|a| {
                let b = match cur(a, &p1) {
                    Some((_, Ease::Bezier(x1, y1, x2, y2))) => (x1, y1, x2, y2),
                    Some((_, Ease::Linear)) => {
                        set(a, &p1, Ease::Bezier(0.33, 0.33, 0.67, 0.67), false);
                        (0.33, 0.33, 0.67, 0.67)
                    }
                    _ => return,
                };
                let d = |a: f64, b: f64| (a - x).hypot((b - y) * 0.7);
                h1.set(Some((d(b.2, b.3) < d(b.0, b.1)) as u8));
            });
        })
        .pointer("pointermove", move |ev| {
            let Some(k) = h2.get() else { return };
            let (x, y) = at(&c2, &ev);
            app(|a| {
                let Some((_, Ease::Bezier(x1, y1, x2, y2))) = cur(a, &p2) else { return };
                let (x, y) = (x.clamp(0., 1.), y.clamp(LO, HI));
                // Imán a los extremos verticales.
                let y = if y.abs() < 0.03 { 0. } else if (y - 1.).abs() < 0.03 { 1. } else { y };
                let r = |v: f64| (v * 1000.).round() / 1000.;
                let e = if k == 0 { Ease::Bezier(r(x), r(y), x2, y2) } else { Ease::Bezier(x1, y1, r(x), r(y)) };
                set(a, &p2, e, false);
            });
        })
        .pointer("pointerup", move |_| {
            h3.set(None);
            app(|a| a.commit());
        });
    let mut ps = div("presets");
    for (name, e) in PRESETS {
        let (pc, px) = canvas(44, 32, "");
        px.set_stroke_style_str("#ff6a3d");
        px.set_line_width(1.8);
        plot(&px, &e, 44., 32., 5., -0.2, 1.2);
        let p = path.clone();
        ps = ps.kid(&el("button", "preset").attr("type", "button").kid(&pc).kid(&span("", name)).click(move || {
            app(|a| {
                set(a, &p, e, false);
                a.commit();
                a.dirty.panel = true;
            })
        }));
    }
    let out = div("curvebox").kid(&cv).kid(&ps);
    let kind = cur(a, &path).map(|c| c.1);
    let mut nums = div("scrubs");
    // Parámetros de las curvas físicas.
    let specs: &[(&str, f64, f64, f64)] = match kind {
        Some(Ease::Bounce(..)) => &[("Rebotes", 1., 12., 1.), ("Amplitud", 0.05, 0.9, 0.01)],
        Some(Ease::Elastic(..)) => &[("Ciclos", 0.5, 15., 0.1), ("Amortiguación", 0.5, 20., 0.1)],
        Some(Ease::Steps(_)) => &[("Escalones", 1., 60., 1.)],
        _ => &[],
    };
    for (i, (l, lo, hi, st)) in specs.iter().enumerate() {
        let (p1, p2) = (path.clone(), path.clone());
        nums = nums.kid(&scrub(
            a,
            n(0, l, *lo, *hi, *st, ""),
            Rc::new(move |a| {
                Some(match cur(a, &p1)?.1 {
                    Ease::Bounce(x, y) | Ease::Elastic(x, y) => [x, y][i],
                    Ease::Steps(x) => x,
                    _ => 0.,
                })
            }),
            Rc::new(move |a, v| {
                let e = match cur(a, &p2).map(|c| c.1) {
                    Some(Ease::Bounce(x, y)) => if i == 0 { Ease::Bounce(v, y) } else { Ease::Bounce(x, v) },
                    Some(Ease::Elastic(x, y)) => if i == 0 { Ease::Elastic(v, y) } else { Ease::Elastic(x, v) },
                    Some(Ease::Steps(_)) => Ease::Steps(v),
                    _ => return,
                };
                set(a, &p2, e, false)
            }),
        ));
    }
    let p3 = path.clone();
    let p4 = path.clone();
    let rep = a.layer().and_then(|l| l.prop(&path)).map_or(0, |p| p.rep as usize);
    out.kid(&nums)
        .kid(&btn("Aplicar a todos los tramos", "btn wide").click(move || {
            app(|a| {
                if let Some((_, e)) = cur(a, &p3) {
                    set(a, &p3, e, true);
                    a.commit();
                }
            })
        }))
        .kid(&div("line").kid(&span("", "Al terminar")).kid(&seg(&[("", "Parar"), ("", "Repetir"), ("", "Ida y vuelta")], rep, move |i| {
            let p = p4.clone();
            app(|a| {
                a.edit_layer(|l| {
                    if let Some(q) = l.prop_mut(&p) {
                        q.rep = [Repeat::None, Repeat::Loop, Repeat::PingPong][i];
                    }
                })
            })
        })))
}
