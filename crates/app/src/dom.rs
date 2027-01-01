//! Constructor mínimo de DOM y utilidades asíncronas.

use js_sys::{Function, Promise, Reflect};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Document, Event, HtmlElement, HtmlInputElement, PointerEvent, Window};

pub fn win() -> Window {
    web_sys::window().expect("window")
}
pub fn doc() -> Document {
    win().document().expect("document")
}
pub fn now() -> f64 {
    js_sys::global()
        .unchecked_into::<web_sys::WorkerGlobalScope>()
        .performance()
        .map_or_else(js_sys::Date::now, |p| p.now())
}
pub fn err(e: JsValue) -> String {
    Reflect::get(&e, &"message".into())
        .ok()
        .and_then(|m| m.as_string())
        .or_else(|| e.as_string())
        .unwrap_or_else(|| format!("{e:?}"))
}
pub async fn wait<T: JsCast>(p: Promise<T>) -> Result<JsValue, String> {
    JsFuture::from(p.unchecked_into::<Promise>()).await.map_err(err)
}
pub fn spawn(f: impl std::future::Future<Output = ()> + 'static) {
    wasm_bindgen_futures::spawn_local(f)
}
/// Cede el hilo durante `ms` milisegundos (funciona en ventana y worker).
pub async fn sleep(ms: i32) {
    let p = Promise::new(&mut |ok, _| {
        let g = js_sys::global();
        if let Ok(f) = Reflect::get(&g, &"setTimeout".into()) {
            let _ = f.unchecked_into::<Function>().call2(&g, &ok, &ms.into());
        }
    });
    let _ = JsFuture::from(p).await;
}
pub fn uid() -> String {
    let r = || (js_sys::Math::random() * 1e9) as u64;
    format!("{:x}{:x}{:x}", js_sys::Date::now() as u64, r(), r())
}

/// Espera un evento de éxito o error en un `EventTarget`.
pub async fn event(t: &web_sys::EventTarget, ok: &str, bad: &str, timeout_ms: i32) -> Result<(), String> {
    let t = t.clone();
    let (ok, bad) = (ok.to_string(), bad.to_string());
    let p = Promise::new(&mut |res, rej| {
        let o = web_sys::AddEventListenerOptions::new();
        o.set_once(true);
        let _ = t.add_event_listener_with_callback_and_add_event_listener_options(&ok, &res, &o);
        let _ = t.add_event_listener_with_callback_and_add_event_listener_options(&bad, &rej, &o);
        let g = js_sys::global();
        if let Ok(f) = Reflect::get(&g, &"setTimeout".into()) {
            let _ = f.unchecked_into::<Function>().call3(&g, &rej, &timeout_ms.into(), &"tiempo agotado".into());
        }
    });
    JsFuture::from(p).await.map(|_| ()).map_err(err)
}

#[derive(Clone)]
pub struct El(pub HtmlElement);

pub fn el(tag: &str, class: &str) -> El {
    let e: HtmlElement = doc().create_element(tag).expect("elemento").unchecked_into();
    if !class.is_empty() {
        e.set_class_name(class);
    }
    El(e)
}
pub fn div(class: &str) -> El {
    el("div", class)
}
pub fn span(class: &str, t: &str) -> El {
    el("span", class).text(t)
}
pub fn icon(name: &str) -> El {
    let e = span("ico", "");
    e.0.set_inner_html(&crate::icons::svg(name));
    e
}
/// Botón con icono y nombre accesible.
pub fn ibtn(ic: &str, label: &str, class: &str) -> El {
    el("button", class).attr("type", "button").attr("aria-label", label).attr("title", label).kid(&icon(ic))
}
pub fn btn(label: &str, class: &str) -> El {
    el("button", class).attr("type", "button").text(label)
}

impl El {
    pub fn text(self, t: &str) -> Self {
        self.0.set_text_content(Some(t));
        self
    }
    pub fn attr(self, k: &str, v: &str) -> Self {
        let _ = self.0.set_attribute(k, v);
        self
    }
    pub fn css(self, k: &str, v: &str) -> Self {
        let _ = self.0.style().set_property(k, v);
        self
    }
    pub fn kid(self, c: &El) -> Self {
        let _ = self.0.append_child(&c.0);
        self
    }
    pub fn kids<'a>(self, c: impl IntoIterator<Item = &'a El>) -> Self {
        for k in c {
            let _ = self.0.append_child(&k.0);
        }
        self
    }
    pub fn on(self, ev: &str, f: impl FnMut(Event) + 'static) -> Self {
        let c = Closure::<dyn FnMut(Event)>::new(f).into_js_value();
        let _ = self.0.add_event_listener_with_callback(ev, c.unchecked_ref());
        self
    }
    pub fn click(self, mut f: impl FnMut() + 'static) -> Self {
        self.on("click", move |e| {
            e.stop_propagation();
            f()
        })
    }
    pub fn pointer(self, ev: &str, mut f: impl FnMut(PointerEvent) + 'static) -> Self {
        self.on(ev, move |e| f(e.unchecked_into()))
    }
    pub fn class(&self, c: &str, on: bool) {
        let _ = self.0.class_list().toggle_with_force(c, on);
    }
    pub fn clear(&self) {
        self.0.set_text_content(None);
    }
    pub fn set(&self, t: &str) {
        self.0.set_text_content(Some(t));
    }
    pub fn input(&self) -> &HtmlInputElement {
        self.0.unchecked_ref()
    }
    pub fn rect(&self) -> [f64; 4] {
        let r = self.0.get_bounding_client_rect();
        [r.left(), r.top(), r.width(), r.height()]
    }
    pub fn remove(&self) {
        self.0.remove()
    }
}
pub fn listen(t: &web_sys::EventTarget, ev: &str, f: impl FnMut(Event) + 'static) {
    let c = Closure::<dyn FnMut(Event)>::new(f).into_js_value();
    let _ = t.add_event_listener_with_callback(ev, c.unchecked_ref());
}
/// Escucha que puede cancelar el gesto por defecto del navegador.
pub fn listen_active(t: &web_sys::EventTarget, ev: &str, f: impl FnMut(Event) + 'static) {
    let c = Closure::<dyn FnMut(Event)>::new(f).into_js_value();
    let o = web_sys::AddEventListenerOptions::new();
    o.set_passive(false);
    let _ = t.add_event_listener_with_callback_and_add_event_listener_options(ev, c.unchecked_ref(), &o);
}
pub fn mobile() -> bool {
    win().inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(1000.) < 860.
}
pub fn get(o: &JsValue, k: &str) -> JsValue {
    Reflect::get(o, &k.into()).unwrap_or_default()
}
pub fn put(o: &JsValue, k: &str, v: &JsValue) {
    let _ = Reflect::set(o, &k.into(), v);
}
/// Objeto JS a partir de pares clave-valor.
pub fn obj(kv: &[(&str, JsValue)]) -> JsValue {
    let o: JsValue = js_sys::Object::new().into();
    for (k, v) in kv {
        put(&o, k, v);
    }
    o
}
