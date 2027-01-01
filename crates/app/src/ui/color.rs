//! Selector de color propio: plano saturación-valor, tono, opacidad y muestras.

use crate::dom::*;
use wasm_bindgen::JsValue;
use crate::raster::css;
use crate::state::*;
use crate::ui::widgets::key_btn;
use std::cell::RefCell;
use std::rc::Rc;
use vaiven_core::math::{hex, parse_color};

pub type GetC = Rc<dyn Fn(&App) -> Option<[f64; 4]>>;
pub type SetC = Rc<dyn Fn(&mut App, [f64; 4])>;

thread_local!(static RECENT: RefCell<Vec<[f64; 4]>> = const { RefCell::new(vec![]) });
const SWATCHES: [&str; 16] = [
    "#ffffff", "#000000", "#ff6a3d", "#ffc247", "#ffe9a8", "#6fd08c", "#1f9d8b", "#4fb7e8", "#3455db", "#8f8bff", "#5a2fb8", "#e07bd0", "#d42a5b", "#7b1e2b", "#8d86a3", "#2b2638",
];

pub fn to_hsv(c: [f64; 4]) -> [f64; 3] {
    let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let d = mx - mn;
    let h = if d < 1e-9 {
        0.
    } else if mx == c[0] {
        ((c[1] - c[2]) / d).rem_euclid(6.)
    } else if mx == c[1] {
        (c[2] - c[0]) / d + 2.
    } else {
        (c[0] - c[1]) / d + 4.
    };
    [h / 6., if mx > 0. { d / mx } else { 0. }, mx]
}
pub fn from_hsv(h: [f64; 3], a: f64) -> [f64; 4] {
    let f = |n: f64| {
        let k = (n + h[0] * 6.) % 6.;
        h[2] - h[2] * h[1] * k.min(4. - k).clamp(0., 1.)
    };
    [f(5.), f(3.), f(1.), a]
}

/// Muestra que abre el selector.
pub fn swatch(a: &mut App, label: &str, get: GetC, set: SetC) -> El {
    let chip = div("chip");
    let inner = div("");
    let chip = chip.kid(&inner);
    let g = get.clone();
    let f = move |a: &App| {
        if let Some(c) = g(a) {
            let _ = inner.0.style().set_property("background", &css(&c));
        }
    };
    f(a);
    a.binds.push(Box::new(f));
    let l = label.to_string();
    el("button", "swatch")
        .attr("type", "button")
        .attr("aria-label", &format!("Color: {label}"))
        .kid(&chip)
        .kid(&span("", label))
        .click(move || open(&l, get.clone(), set.clone()))
}
/// Fila de color animable.
pub fn color_row(a: &mut App, path: &str, label: &str) -> El {
    let (p1, p2) = (path.to_string(), path.to_string());
    let s = swatch(
        a,
        label,
        Rc::new(move |a| a.layer().and_then(|l| l.prop(&p1)).map(|p| p.at(a.lt()))),
        Rc::new(move |a, c| a.set_prop(&p2, |v| *v = c)),
    );
    div("prop line").kid(&s).kid(&key_btn(a, path))
}

fn open(label: &str, get: GetC, set: SetC) {
    let c0 = app(|a| get(a)).unwrap_or([1.; 4]);
    let st = Rc::new(RefCell::new((to_hsv(c0), c0[3])));
    let (body, _root) = super::sheet(label, "side");
    let plane = div("plane").kid(&div("white")).kid(&div("black"));
    let knob = div("knob");
    let plane = plane.kid(&knob);
    let (hue, hk) = (div("slider hue"), div("knob"));
    let hue = hue.kid(&hk);
    let (alpha, ak) = (div("slider alpha"), div("knob"));
    let ag = div("grad");
    let alpha = alpha.kid(&ag).kid(&ak);
    let hx = el("input", "field mono").attr("type", "text").attr("aria-label", "Código hexadecimal").attr("maxlength", "9");
    let paint = {
        let (st, plane, hx) = (st.clone(), plane.clone(), hx.clone());
        move || {
            let (h, al) = *st.borrow();
            let c = from_hsv(h, al);
            let pure = css(&from_hsv([h[0], 1., 1.], 1.));
            let _ = plane.0.style().set_property("background", &pure);
            let pos = |e: &El, x: f64, y: f64, c: &str| {
                let s = e.0.style();
                let _ = s.set_property("left", &format!("{:.2}%", x * 100.));
                let _ = s.set_property("top", &format!("{:.2}%", y * 100.));
                let _ = s.set_property("background", c);
            };
            pos(&knob, h[1], 1. - h[2], &css(&[c[0], c[1], c[2], 1.]));
            pos(&hk, h[0], 0.5, &pure);
            pos(&ak, al, 0.5, &css(&c));
            let _ = ag.0.style().set_property("background", &format!("linear-gradient(90deg,transparent,{})", css(&[c[0], c[1], c[2], 1.])));
            hx.input().set_value(&hex(&c));
        }
    };
    paint();
    let apply = {
        let (st, set, paint) = (st.clone(), set.clone(), paint.clone());
        move || {
            let (h, al) = *st.borrow();
            app(|a| set(a, from_hsv(h, al)));
            paint();
        }
    };
    let drag = |e: &El, f: Rc<dyn Fn(f64, f64)>| {
        let (e1, e2, f2) = (e.clone(), e.clone(), f.clone());
        let go = |e: &El, ev: &web_sys::PointerEvent, f: &dyn Fn(f64, f64)| {
            let r = e.rect();
            f(((ev.client_x() as f64 - r[0]) / r[2]).clamp(0., 1.), ((ev.client_y() as f64 - r[1]) / r[3]).clamp(0., 1.));
        };
        let _ = e
            .clone()
            .pointer("pointerdown", move |ev| {
                let _ = e1.0.set_pointer_capture(ev.pointer_id());
                go(&e1, &ev, &*f);
            })
            .pointer("pointermove", move |ev| {
                if e2.0.has_pointer_capture(ev.pointer_id()) {
                    go(&e2, &ev, &*f2);
                }
            })
            .pointer("pointerup", |_| {
                app(|a| a.commit());
            });
    };
    let (s1, a1) = (st.clone(), apply.clone());
    drag(&plane, Rc::new(move |x, y| {
        {
            let mut s = s1.borrow_mut();
            s.0[1] = x;
            s.0[2] = 1. - y;
        }
        a1()
    }));
    let (s1, a1) = (st.clone(), apply.clone());
    drag(&hue, Rc::new(move |x, _| {
        s1.borrow_mut().0[0] = x.min(0.9999);
        a1()
    }));
    let (s1, a1) = (st.clone(), apply.clone());
    drag(&alpha, Rc::new(move |x, _| {
        s1.borrow_mut().1 = x;
        a1()
    }));
    let pick = {
        let (st, apply) = (st.clone(), apply.clone());
        move |c: [f64; 4]| {
            *st.borrow_mut() = (to_hsv(c), c[3]);
            apply();
            app(|a| a.commit());
        }
    };
    let (p2, h2) = (pick.clone(), hx.clone());
    let hx = hx.on("change", move |_| {
        let v = h2.input().value();
        let v = if v.starts_with('#') { v } else { format!("#{v}") };
        if let Some(c) = parse_color(&v) {
            p2(c)
        }
    });
    let mut sw = div("swatches");
    let recent = RECENT.with(|r| r.borrow().clone());
    for c in recent.into_iter().chain(SWATCHES.iter().filter_map(|s| parse_color(s))) {
        let p = pick.clone();
        sw = sw.kid(&el("button", "dot").attr("type", "button").attr("aria-label", &hex(&c)).css("background", &css(&c)).click(move || p(c)));
    }
    let mut tools = div("row").kid(&hx);
    // Cuentagotas del sistema, donde exista.
    if let Ok(ctor) = wasm_bindgen::JsCast::dyn_into::<js_sys::Function>(get_js("EyeDropper")) {
        let p = pick.clone();
        tools = tools.kid(&btn("Cuentagotas", "btn").click(move || {
            let (ctor, p) = (ctor.clone(), p.clone());
            spawn(async move {
                let Ok(o) = js_sys::Reflect::construct(&ctor, &js_sys::Array::new()) else { return };
                let Ok(f) = wasm_bindgen::JsCast::dyn_into::<js_sys::Function>(crate::dom::get(&o, "open")) else { return };
                let Ok(r) = f.call0(&o) else { return };
                if let Ok(r) = wait::<JsValue>(wasm_bindgen::JsCast::unchecked_into(r)).await {
                    if let Some(c) = crate::dom::get(&r, "sRGBHex").as_string().and_then(|s| parse_color(&s)) {
                        p(c)
                    }
                }
            })
        }));
    }
    let _ = body.kids(&[plane, hue, alpha, tools, sw]);
    RECENT.with(|r| {
        let mut r = r.borrow_mut();
        r.retain(|c| *c != c0);
        r.insert(0, c0);
        r.truncate(8);
    });
}
fn get_js(k: &str) -> wasm_bindgen::JsValue {
    crate::dom::get(&js_sys::global(), k)
}
