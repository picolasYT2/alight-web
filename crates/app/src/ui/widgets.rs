//! Controles reutilizables: deslizadores arrastrables, conmutadores y filas de propiedad.

use crate::dom::*;
use crate::state::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::JsCast;

pub type Get = Rc<dyn Fn(&App) -> Option<f64>>;
pub type Set = Rc<dyn Fn(&mut App, f64)>;

/// Formato de un número: `k` convierte el valor interno en el mostrado.
#[derive(Clone)]
pub struct N {
    pub c: usize,
    pub l: String,
    pub k: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub u: &'static str,
    /// Barra de nivel (rango cerrado) en lugar de arrastre libre.
    pub bar: bool,
}
pub fn n(c: usize, l: &str, min: f64, max: f64, step: f64, u: &'static str) -> N {
    N { c, l: l.into(), k: 1., min, max, step, u, bar: false }
}
impl N {
    pub fn k(mut self, k: f64) -> Self {
        self.k = k;
        self
    }
    pub fn bar(mut self) -> Self {
        self.bar = true;
        self
    }
    fn show(&self, v: f64) -> String {
        let d = if self.step >= 1. { 1 } else if self.step >= 0.1 { 2 } else { 3 };
        let s = format!("{:.*}", d, v);
        let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
        format!("{}{}", if s == "-0" { "0" } else { s }, self.u)
    }
}

/// Número arrastrable; un toque abre la edición con teclado.
pub fn scrub(a: &mut App, n: N, get: Get, set: Set) -> El {
    let fill = div("fillbar");
    let val = span("val", "");
    let e = div("scrub")
        .attr("role", "slider")
        .attr("tabindex", "0")
        .attr("aria-label", &n.l)
        .attr("aria-valuemin", &n.min.to_string())
        .attr("aria-valuemax", &n.max.to_string())
        .kid(&fill)
        .kid(&span("nm", &n.l))
        .kid(&val);
    e.class("bar", n.bar);
    {
        let (n, get, val, fill, e) = (n.clone(), get.clone(), val.clone(), fill.clone(), e.clone());
        let f = move |a: &App| {
            if let Some(v) = get(a) {
                let v = v * n.k;
                val.set(&n.show(v));
                let _ = e.0.set_attribute("aria-valuenow", &format!("{v:.3}"));
                if n.bar {
                    let q = ((v - n.min) / (n.max - n.min)).clamp(0., 1.);
                    let _ = fill.0.style().set_property("width", &format!("{:.1}%", q * 100.));
                }
            }
        };
        f(a);
        a.binds.push(Box::new(f));
    }
    // Estado del arrastre: x inicial, valor inicial y si ya se movió.
    let st: Rc<RefCell<Option<(f64, f64, bool)>>> = Rc::default();
    let apply = {
        let (n, set) = (n.clone(), set.clone());
        move |a: &mut App, v: f64| set(a, (v.clamp(n.min, n.max)) / n.k)
    };
    let (s1, s2, s3) = (st.clone(), st.clone(), st.clone());
    let (g1, n1, e1, e2) = (get.clone(), n.clone(), e.clone(), e.clone());
    let (ap1, ap2, ap3) = (apply.clone(), apply.clone(), apply.clone());
    let n2 = n.clone();
    let get2 = get.clone();
    let (get3, n3) = (get.clone(), n.clone());
    let editing = Rc::new(Cell::new(false));
    let ed2 = editing.clone();
    e.pointer("pointerdown", move |ev| {
        if ev.button() != 0 || ed2.get() {
            return;
        }
        let _ = e1.0.set_pointer_capture(ev.pointer_id());
        let v = app(|a| g1(a)).unwrap_or(0.) * n1.k;
        *s1.borrow_mut() = Some((ev.client_x() as f64, v, false));
    })
    .pointer("pointermove", move |ev| {
        let mut s = s2.borrow_mut();
        let Some((x0, v0, moved)) = s.as_mut() else { return };
        let dx = ev.client_x() as f64 - *x0;
        if !*moved && dx.abs() < 4. {
            return;
        }
        *moved = true;
        let fine = if ev.shift_key() { 0.1 } else { 1. };
        let d = if n2.bar { dx / e2.rect()[2].max(1.) * (n2.max - n2.min) } else { dx * n2.step };
        let v = *v0 + d * fine;
        let q = n2.step * if n2.bar { 0.5 } else { 1. } * fine;
        let v = (v / q).round() * q;
        app(|a| ap1(a, v));
    })
    .pointer("pointerup", move |ev| {
        let Some((_, v, moved)) = s3.borrow_mut().take() else { return };
        if moved {
            app(|a| a.commit());
            return;
        }
        // Edición directa.
        let t: El = El(ev.current_target().expect("destino").unchecked_into());
        if editing.replace(true) {
            return;
        }
        let i = el("input", "num")
            .attr("type", "text")
            .attr("inputmode", "decimal")
            .attr("value", &format!("{}", (v * 1000.).round() / 1000.));
        let done = Rc::new(Cell::new(false));
        let fin = {
            let (i, ap, done, ed) = (i.clone(), ap2.clone(), done.clone(), editing.clone());
            move |ok: bool| {
                if done.replace(true) {
                    return;
                }
                let v = i.input().value().replace(',', ".").trim().parse::<f64>().ok();
                i.remove();
                ed.set(false);
                if let (true, Some(v)) = (ok, v.filter(|v| v.is_finite())) {
                    app(|a| {
                        ap(a, v);
                        a.commit();
                    });
                }
            }
        };
        let (f1, f2) = (fin.clone(), fin);
        let i = i
            .on("keydown", move |e| {
                e.stop_propagation();
                match e.unchecked_into::<web_sys::KeyboardEvent>().key().as_str() {
                    "Enter" => f1(true),
                    "Escape" => f1(false),
                    _ => {}
                }
            })
            .on("blur", move |_| f2(true))
            .on("pointerdown", |e| e.stop_propagation());
        let _ = t.kid(&i);
        let _ = i.0.focus();
        i.input().select();
    })
    .pointer("pointercancel", move |_| {
        if st.borrow_mut().take().is_some() {
            app(|a| a.cancel());
        }
    })
    .on("keydown", move |e| {
        let k: web_sys::KeyboardEvent = e.clone().unchecked_into();
        let d = match k.key().as_str() {
            "ArrowRight" | "ArrowUp" => 1.,
            "ArrowLeft" | "ArrowDown" => -1.,
            _ => return,
        };
        e.prevent_default();
        e.stop_propagation();
        let m = if k.shift_key() { 10. } else { 1. };
        let v = app(|a| get2(a)).unwrap_or(0.) * n3.k + d * m * n3.step;
        app(|a| {
            ap3(a, v);
            a.commit();
        });
        let _ = &get3;
    })
}

/// Botón de fotograma clave ligado a una propiedad.
pub fn key_btn(a: &mut App, path: &str) -> El {
    let p = path.to_string();
    let b = ibtn("key", "Fotograma clave", "key").click(move || {
        app(|a| a.toggle_key(&p));
    });
    let (b2, p2) = (b.clone(), path.to_string());
    let f = move |a: &App| {
        let t = a.lt();
        let q = a.layer().and_then(|l| l.prop(&p2));
        b2.class("has", q.is_some_and(|q| q.animated()));
        b2.class("here", q.is_some_and(|q| q.key_at(t).is_some()));
    };
    f(a);
    a.binds.push(Box::new(f));
    b
}

/// Fila de propiedad animable: nombre, controles, clave y curva.
pub fn prop_row(a: &mut App, path: &str, label: &str, ns: &[N]) -> El {
    let many = a.layer().and_then(|l| l.prop(path)).is_some_and(|p| p.keys.len() > 1);
    let head = div("prop-head").kid(&span("prop-name", label));
    let p = path.to_string();
    let head = if many {
        let b = ibtn("curve", "Curva de animación", "ghost sm").click(move || {
            app(|a| {
                a.focus = if a.focus.as_deref() == Some(&p) { None } else { Some(p.clone()) };
                a.dirty.panel = true;
            })
        });
        b.class("on", a.focus.as_deref() == Some(path));
        head.kid(&b)
    } else {
        head
    };
    let head = head.kid(&key_btn(a, path));
    let mut g = div("scrubs");
    for q in ns {
        g = g.kid(&prop_scrub(a, path, q.clone()));
    }
    let r = div("prop").kid(&head).kid(&g);
    if many && a.focus.as_deref() == Some(path) {
        return r.kid(&super::curve::editor(a, path));
    }
    r
}
pub fn prop_scrub(a: &mut App, path: &str, q: N) -> El {
    let (p1, p2, c) = (path.to_string(), path.to_string(), q.c);
    scrub(
        a,
        q,
        Rc::new(move |a| a.layer().and_then(|l| l.prop(&p1)).map(|p| p.at(a.lt())[c])),
        Rc::new(move |a, v| a.set_prop(&p2, |x| x[c] = v)),
    )
}

pub fn seg(opts: &[(&str, &str)], cur: usize, f: impl Fn(usize) + 'static) -> El {
    let f = Rc::new(f);
    let mut g = div("seg").attr("role", "radiogroup");
    for (i, (ic, l)) in opts.iter().enumerate() {
        let f = f.clone();
        let b = if ic.is_empty() { btn(l, "") } else { ibtn(ic, l, "") };
        let b = b.attr("role", "radio").attr("aria-checked", if i == cur { "true" } else { "false" }).click(move || f(i));
        b.class("on", i == cur);
        g = g.kid(&b);
    }
    g
}
pub fn select(label: &str, opts: &[String], cur: usize, f: impl Fn(usize) + 'static) -> El {
    let mut s = el("select", "field").attr("aria-label", label);
    for (i, o) in opts.iter().enumerate() {
        let p = el("option", "").attr("value", &i.to_string()).text(o);
        if i == cur {
            p.0.set_attribute("selected", "").ok();
        }
        s = s.kid(&p);
    }
    let s2 = s.clone();
    let s = s.on("change", move |_| f(s2.0.unchecked_ref::<web_sys::HtmlSelectElement>().selected_index().max(0) as usize));
    el("label", "line").kid(&span("", label)).kid(&s)
}
pub fn toggle(label: &str, on: bool, f: impl Fn(bool) + 'static) -> El {
    let b = el("button", "switch").attr("type", "button").attr("role", "switch").attr("aria-label", label);
    let st = Rc::new(Cell::new(on));
    let b2 = b.clone();
    let paint = move |v: bool| {
        b2.class("on", v);
        let _ = b2.0.set_attribute("aria-checked", if v { "true" } else { "false" });
    };
    paint(on);
    let b = b.kid(&span("", "")).click(move || {
        st.set(!st.get());
        paint(st.get());
        f(st.get());
    });
    div("line").kid(&span("", label)).kid(&b)
}
pub fn section(t: &str) -> El {
    el("h3", "sec").text(t)
}
