//! Diálogo de exportación y control del worker.

use crate::audio;
use crate::dom::*;
use crate::state::*;
use crate::ui::widgets::{seg, select, toggle};
use crate::ui::*;
use crate::worker::{audio_config, video_config, Format, Opts};
use crate::fonts;
use js_sys::Array;
use std::cell::RefCell;
use std::collections::HashMap;
use wasm_bindgen::{prelude::*, JsCast};
use web_sys::{AudioEncoder, HtmlVideoElement, MessageEvent, VideoEncoder, Worker, WorkerOptions, WorkerType};

#[derive(Clone)]
struct Choice {
    format: Format,
    /// Lado menor de salida.
    res: f64,
    fps: f64,
    quality: usize,
    codec: usize,
    dither: bool,
    transparent: bool,
}
const RES: [f64; 7] = [240., 360., 480., 720., 1080., 1440., 2160.];
const CODECS: [(&str, &str); 4] = [("avc1", "H.264 (máxima compatibilidad)"), ("hvc1", "HEVC / H.265"), ("vp09", "VP9"), ("av01", "AV1")];

fn size(w: f64, h: f64, res: f64) -> (u32, u32) {
    let k = res / w.min(h);
    let k = k.min(3840. / w.max(h));
    let e = |v: f64| ((v * k / 2.).round() * 2.).max(2.) as u32;
    (e(w), e(h))
}

/// Primera variante del códec que el navegador acepta para ese tamaño.
async fn find_codec(family: &str, o: &mut Opts) -> bool {
    if get(&js_sys::global(), "VideoEncoder").is_undefined() {
        return false;
    }
    let big = o.w * o.h > 1920 * 1088 || o.fps > 31. && o.w * o.h > 1280 * 720;
    let l: &[&str] = match (family, big) {
        ("avc1", false) => &["avc1.640028", "avc1.4d0028", "avc1.42e028", "avc1.42001f"],
        ("avc1", true) => &["avc1.640033", "avc1.64002a", "avc1.4d0033", "avc1.42e033"],
        ("hvc1", false) => &["hvc1.1.6.L120.B0"],
        ("hvc1", true) => &["hvc1.1.6.L153.B0"],
        ("vp09", false) => &["vp09.00.40.08"],
        ("vp09", true) => &["vp09.00.51.08"],
        ("av01", false) => &["av01.0.08M.08"],
        _ => &["av01.0.13M.08", "av01.0.12M.08"],
    };
    for c in l {
        o.codec = c.to_string();
        if let Ok(r) = wait(VideoEncoder::is_config_supported(&video_config(o))).await {
            if get(&r, "supported").as_bool() == Some(true) {
                return true;
            }
        }
    }
    false
}
async fn find_audio() -> String {
    if get(&js_sys::global(), "AudioEncoder").is_undefined() {
        return String::new();
    }
    for c in ["mp4a.40.2", "opus"] {
        if let Ok(r) = wait(AudioEncoder::is_config_supported(audio_config(c).unchecked_ref())).await {
            if get(&r, "supported").as_bool() == Some(true) {
                return c.into();
            }
        }
    }
    String::new()
}

pub fn open() {
    let (w, h, fps, dur) = app(|a| {
        if a.playing {
            a.stop()
        }
        (a.doc.w, a.doc.h, a.doc.fps, a.doc.dur())
    });
    if dur < 1. {
        toast("Añade al menos una capa antes de exportar");
        return;
    }
    let (b, root) = sheet("Exportar", "");
    let near = RES.iter().copied().min_by(|p, q| (p - w.min(h)).abs().total_cmp(&(q - w.min(h)).abs())).unwrap_or(1080.);
    let st = Rc::new(RefCell::new(Choice { format: Format::Mp4, res: near, fps, quality: 1, codec: 0, dither: true, transparent: false }));
    draw(&b, &root, st, w, h, dur);
}

fn bitrate(w: u32, h: u32, fps: f64, q: usize) -> f64 {
    // Bits por píxel y fotograma, con menos peso a cadencias altas.
    let bpp = [0.06, 0.11, 0.2][q];
    (w as f64 * h as f64 * fps.powf(0.75) * 30f64.powf(0.25) * bpp).clamp(300_000., 120_000_000.)
}

fn draw(b: &El, root: &El, st: Rc<RefCell<Choice>>, w: f64, h: f64, dur: f64) {
    b.clear();
    let c = st.borrow().clone();
    let again = {
        let (b, root, st) = (b.clone(), root.clone(), st.clone());
        move |f: &dyn Fn(&mut Choice)| {
            f(&mut st.borrow_mut());
            draw(&b, &root, st.clone(), w, h, dur);
        }
    };
    let fs = [Format::Mp4, Format::Gif, Format::Png, Format::Frames];
    let (a1, a2, a3, a4, a5, a6, a7) = (again.clone(), again.clone(), again.clone(), again.clone(), again.clone(), again.clone(), again);
    let cur = fs.iter().position(|f| *f == c.format).unwrap_or(0);
    let mut e = b.clone().kid(&seg(&[("", "Video MP4"), ("", "GIF"), ("", "Imagen PNG"), ("", "Secuencia")], cur, move |i| {
        a1(&|c| {
            c.format = fs[i];
            if fs[i] == Format::Gif {
                c.res = c.res.min(480.);
                c.fps = if c.fps > 25. { 25. } else { c.fps };
            }
        })
    }));
    let names: Vec<String> = RES.iter().map(|r| {
        let (x, y) = size(w, h, *r);
        format!("{x} × {y}")
    }).collect();
    e = e.kid(&select("Tamaño", &names, RES.iter().position(|r| *r == c.res).unwrap_or(4), move |i| a2(&|c| c.res = RES[i])));
    if c.format != Format::Png {
        let i = home::FPS.iter().position(|f| (*f - c.fps).abs() < 0.01).unwrap_or(4);
        e = e.kid(&select("Fotogramas por segundo", &home::FPS.map(|f| f.to_string()), i, move |i| a3(&|c| c.fps = home::FPS[i])));
    }
    let (ow, oh) = size(w, h, c.res);
    if c.format == Format::Mp4 {
        e = e
            .kid(&select("Códec", &CODECS.map(|c| c.1.to_string()), c.codec, move |i| a4(&|c| c.codec = i)))
            .kid(&seg(&[("", "Ligera"), ("", "Alta"), ("", "Máxima")], c.quality, move |i| a5(&|c| c.quality = i)));
        let r = bitrate(ow, oh, c.fps, c.quality);
        e = e.kid(&el("p", "muted").text(&format!("{:.1} Mb/s · tamaño estimado {:.1} MB", r / 1e6, r * dur / 8e9)));
    } else {
        e = e.kid(&toggle("Fondo transparente", c.transparent, move |v| a6(&|c| c.transparent = v)));
    }
    if c.format == Format::Gif {
        e = e.kid(&toggle("Tramado suave de color", c.dither, move |v| a7(&|c| c.dither = v)));
    }
    let root = root.clone();
    let _ = e.kid(&btn(if c.format == Format::Png { "Exportar fotograma actual" } else { "Exportar" }, "btn main wide").click(move || {
        root.remove();
        let c = st.borrow().clone();
        spawn(start(c, ow, oh, dur));
    }));
}

/// Videos que la ventana decodifica para el worker cuando WebCodecs no puede.
type Slow = Rc<RefCell<HashMap<Id, HtmlVideoElement>>>;

async fn serve(slow: Slow, id: Id, ms: f64) -> JsValue {
    if ms < 0. {
        let Some(b) = app(|a| a.bank.blobs.get(&id).cloned()) else { return JsValue::NULL };
        return crate::media::image(&b, 4096).await.map_or(JsValue::NULL, Into::into);
    }
    let have = slow.borrow().get(&id).cloned();
    let v = match have {
        Some(v) => v,
        None => {
            let Some(u) = app(|a| a.bank.url(id)) else { return JsValue::NULL };
            let Ok(v) = crate::media::video_element(&u).await else { return JsValue::NULL };
            slow.borrow_mut().insert(id, v.clone());
            v
        }
    };
    let t = (ms / 1000. + 0.001).min((v.duration() - 0.001).max(0.));
    if (v.current_time() - t).abs() > 1e-4 {
        v.set_current_time(t);
        let _ = event(&v, "seeked", "error", 8000).await;
    }
    match win().create_image_bitmap_with_html_video_element(&v) {
        Ok(p) => wait(p).await.unwrap_or(JsValue::NULL),
        Err(_) => JsValue::NULL,
    }
}

async fn start(c: Choice, w: u32, h: u32, dur: f64) {
    save_now().await;
    let (b, root) = sheet("Exportando", "modal small");
    let bar = div("bar-in");
    let info = el("p", "muted").text("Preparando…");
    let stop = btn("Cancelar", "btn wide");
    let _ = b.clone().kid(&div("meter").attr("role", "progressbar").kid(&bar)).kid(&info).kid(&stop);
    let frame = app(|a| a.local());
    let (from, to) = if c.format == Format::Png { (frame, frame + 1.) } else { (0., dur) };
    let cores = win().navigator().hardware_concurrency();
    let mut o = Opts {
        format: c.format,
        w,
        h,
        fps: c.fps,
        from,
        to,
        bitrate: bitrate(w, h, c.fps, c.quality),
        codec: String::new(),
        audio_codec: String::new(),
        dither: c.dither,
        transparent: c.transparent,
        gl: win().location().search().is_ok_and(|s| s.contains("gl=1")),
        threads: (cores as u32).saturating_sub(1).clamp(1, if mobile() { 2 } else { 6 }),
    };
    let fail = |m: &str| {
        b.clear();
        let r = root.clone();
        let _ = b.clone().kid(&el("p", "warn").text(m)).kid(&btn("Cerrar", "btn wide").click(move || r.remove()));
    };
    let mut note = String::new();
    if c.format == Format::Mp4 {
        if !find_codec(CODECS[c.codec].0, &mut o).await {
            // Alternativa: el primer códec que sí funcione aquí.
            let mut ok = false;
            for k in CODECS.iter().filter(|k| k.0 != CODECS[c.codec].0) {
                if find_codec(k.0, &mut o).await {
                    note = format!("{} no está disponible en este navegador; se usó {}.", CODECS[c.codec].1, k.1);
                    ok = true;
                    break;
                }
            }
            if !ok {
                return fail("Este navegador no puede codificar video a ese tamaño. Prueba una resolución menor, GIF o una secuencia PNG, o usa una versión reciente de Chrome, Edge o Safari.");
            }
        }
        o.audio_codec = find_audio().await;
    }
    // Mezcla de audio fuera de línea, con el mismo grafo que la vista previa.
    let mut pcm = None;
    if c.format == Format::Mp4 {
        let doc = app(|a| a.doc.clone());
        // Espera a que termine de decodificarse el sonido del proyecto.
        let mut v = vec![];
        audio::pieces(&doc, &doc.layers, 0., 0., f64::MAX, &mut v);
        let ids: Vec<Id> = v.iter().map(|p| p.media).collect();
        for _ in 0..600 {
            if app(|a| ids.iter().all(|i| a.audio.buf.contains_key(i) || a.audio.silent.contains(i) || !a.bank.blobs.contains_key(i))) {
                break;
            }
            sleep(50).await;
        }
        if let Some(pr) = app(|a| audio::offline(&mut a.audio, &doc, from, to, 48_000.)) {
            info.set("Mezclando el audio…");
            if let Ok(r) = wait(pr).await {
                let r: web_sys::AudioBuffer = r.unchecked_into();
                // Copia a memoria de JavaScript para transferirla sin duplicarla en WASM.
                let f = |c: u32| {
                    get(&r, "getChannelData").dyn_into::<js_sys::Function>().and_then(|f| f.call1(&r, &c.into())).map(|v| js_sys::Float32Array::new(&v)).ok()
                };
                pcm = f(0).zip(f(1));
            }
            if o.audio_codec.is_empty() {
                note += " Este navegador no puede codificar audio: el video se exportó sin sonido.";
            }
        }
    }
    let op = WorkerOptions::new();
    op.set_type(WorkerType::Module);
    let Ok(w_) = Worker::new_with_options("/worker.js", &op) else { return fail("No se pudo iniciar el proceso de exportación") };
    let _ = w_.post_message(&obj(&[("cmd", "init".into()), ("module", wasm_bindgen::module())]));
    let (media, project, title) = app(|a| {
        a.exporting = true;
        let m = Array::new();
        for (id, b) in &a.bank.blobs {
            m.push(&obj(&[("id", (*id as f64).into()), ("blob", b.into())]));
        }
        (m, serde_json::to_string(&*a.doc).unwrap_or_default(), a.doc.title.clone())
    });
    let fs = Array::new();
    for (n, b) in fonts::custom() {
        fs.push(&obj(&[("name", n.into()), ("blob", b.into())]));
    }
    let mut msg = vec![
        ("cmd", JsValue::from("start")),
        ("project", project.into()),
        ("opts", serde_json::to_string(&o).unwrap_or_default().into()),
        ("media", media.into()),
        ("fonts", fs.into()),
    ];
    let tr = Array::new();
    if let Some((l, r)) = pcm {
        tr.push(&l.buffer());
        tr.push(&r.buffer());
        msg.push(("left", l.into()));
        msg.push(("right", r.into()));
    }
    let slow: Slow = Rc::default();
    let end = {
        let (w_, slow) = (w_.clone(), slow.clone());
        move || {
            w_.terminate();
            for (_, v) in slow.borrow_mut().drain() {
                v.set_src("");
            }
            app(|a| {
                a.exporting = false;
                a.redraw(false);
            });
        }
    };
    let (e2, r2) = (end.clone(), root.clone());
    let _ = stop.click(move || {
        e2();
        r2.remove();
        toast("Exportación cancelada");
    });
    let (b2, root2, w2, title2) = (b.clone(), root.clone(), w_.clone(), safe_name(&title));
    let cb = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
        let d = e.data();
        let n = |k: &str| get(&d, k).as_f64().unwrap_or(0.);
        match get(&d, "ev").as_string().as_deref() {
            Some("progress") => {
                let (i, t, ms) = (n("i"), n("n").max(1.), n("ms"));
                let _ = bar.0.style().set_property("width", &format!("{:.1}%", i / t * 100.));
                let left = if i > 2. { ms / i * (t - i) / 1000. } else { 0. };
                info.set(&format!("Fotograma {i} de {t} · quedan {:.0} s", left.ceil()));
            }
            Some("need") => {
                let (s, w) = (slow.clone(), w2.clone());
                let (key, id, ms) = (n("key"), n("id") as Id, n("ms"));
                spawn(async move {
                    let b = serve(s, id, ms).await;
                    let m = obj(&[("cmd", "frame".into()), ("key", key.into()), ("bmp", b.clone())]);
                    let _ = if b.is_object() { w.post_message_with_transfer(&m, &Array::of1(&b)) } else { w.post_message(&m) };
                });
            }
            Some("done") => {
                end();
                let Ok(blob) = get(&d, "blob").dyn_into::<Blob>() else { return };
                let name = format!("{title2}.{}", get(&d, "ext").as_string().unwrap_or_default());
                result(&b2, &root2, blob, name, &note);
            }
            Some("error") => {
                end();
                b2.clear();
                let r = root2.clone();
                let m = get(&d, "msg").as_string().unwrap_or_default();
                let _ = b2.clone().kid(&el("p", "warn").text(&format!("La exportación falló: {m}"))).kid(&btn("Cerrar", "btn wide").click(move || r.remove()));
            }
            _ => {}
        }
    });
    w_.set_onmessage(Some(cb.as_ref().unchecked_ref()));
    cb.forget();
    let (b3, root3) = (b.clone(), root.clone());
    let bad = Closure::<dyn FnMut(web_sys::ErrorEvent)>::new(move |e: web_sys::ErrorEvent| {
        app(|a| a.exporting = false);
        b3.clear();
        let r = root3.clone();
        let _ = b3.clone().kid(&el("p", "warn").text(&format!("El proceso de exportación se interrumpió: {}", e.message()))).kid(&btn("Cerrar", "btn wide").click(move || r.remove()));
    });
    w_.set_onerror(Some(bad.as_ref().unchecked_ref()));
    bad.forget();
    let o = obj(&msg.iter().map(|m| (m.0, m.1.clone())).collect::<Vec<_>>());
    if w_.post_message_with_transfer(&o, &tr).is_err() {
        fail("No se pudieron enviar los archivos al proceso de exportación");
    }
}

fn result(b: &El, root: &El, blob: Blob, name: String, note: &str) {
    b.clear();
    let Ok(u) = web_sys::Url::create_object_url_with_blob(&blob) else { return };
    let mut e = b.clone();
    if name.ends_with("mp4") {
        e = e.kid(&el("video", "preview").attr("src", &u).attr("controls", "").attr("playsinline", ""));
    } else if !name.ends_with("zip") {
        e = e.kid(&el("img", "preview").attr("src", &u).attr("alt", "Resultado de la exportación"));
    }
    e = e.kid(&el("p", "done").attr("data-name", &name).text(&format!("{name} · {:.2} MB", blob.size() / 1e6)));
    if !note.is_empty() {
        e = e.kid(&el("p", "muted").text(note.trim()));
    }
    let (b1, n1, r1) = (blob.clone(), name.clone(), root.clone());
    let mut row = div("row end").kid(&btn("Cerrar", "btn").click(move || r1.remove()));
    // Compartir con otras apps en móviles.
    let nav: JsValue = win().navigator().into();
    if let (Ok(can), true) = (get(&nav, "canShare").dyn_into::<js_sys::Function>(), mobile()) {
        let opt = web_sys::BlobPropertyBag::new();
        opt.set_type(&blob.type_());
        let f = js_sys::Reflect::construct(get(&js_sys::global(), "File").unchecked_ref::<js_sys::Function>(), &Array::of3(&Array::of1(&blob), &name.as_str().into(), &opt));
        if let Ok(f) = f {
            let d = obj(&[("files", Array::of1(&f).into())]);
            if can.call1(&nav, &d).is_ok_and(|v| v.as_bool() == Some(true)) {
                row = row.kid(&btn("Compartir", "btn").click(move || {
                    if let Ok(s) = get(&nav, "share").dyn_into::<js_sys::Function>() {
                        let _ = s.call1(&nav, &d);
                    }
                }));
            }
        }
    }
    let _ = e.kid(&row.kid(&btn("Descargar", "btn main").click(move || download(&b1, &n1))));
    store_last(&blob, &name);
}
/// Conserva el último resultado para poder inspeccionarlo desde la consola y las pruebas.
fn store_last(b: &Blob, name: &str) {
    put(&js_sys::global(), "__vaivenExport", &obj(&[("blob", b.into()), ("name", name.into())]));
}
