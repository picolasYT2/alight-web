//! Medios para la vista previa: imágenes, videos sincronizados y miniaturas.

use crate::dom::*;
use crate::raster::{upload, Rasterizer};
use std::collections::{HashMap, HashSet};
use vaiven_core::*;
use vaiven_render::gpu::Rect;
use vaiven_render::{wgpu, Gpu, MediaTex, Raster, Source, TexRef};
use wasm_bindgen::JsCast;
use web_sys::{Blob, HtmlImageElement, HtmlVideoElement, ImageBitmap, OffscreenCanvas, Url};

struct Vid {
    el: HtmlVideoElement,
    media: Id,
    tex: Option<TexRef>,
    ver: u64,
    shown: f64,
    used: f64,
}

pub struct MediaBank {
    pub blobs: HashMap<Id, Blob>,
    urls: HashMap<Id, String>,
    bitmaps: HashMap<Id, ImageBitmap>,
    images: HashMap<Id, TexRef>,
    vids: HashMap<Id, Vid>,
    pub thumbs: HashMap<Id, Vec<(f64, ImageBitmap)>>,
    pub thumb_busy: HashSet<Id>,
    pub ras: Rasterizer,
    pub playing: bool,
    /// Videos que aún no muestran el fotograma pedido.
    pub pending: bool,
    sizes: HashMap<Id, (f64, f64)>,
}

impl MediaBank {
    pub fn new() -> Result<Self, String> {
        Ok(MediaBank {
            blobs: HashMap::new(),
            urls: HashMap::new(),
            bitmaps: HashMap::new(),
            images: HashMap::new(),
            vids: HashMap::new(),
            thumbs: HashMap::new(),
            thumb_busy: HashSet::new(),
            ras: Rasterizer::new()?,
            playing: false,
            pending: false,
            sizes: HashMap::new(),
        })
    }
    pub fn add(&mut self, id: Id, b: Blob, bmp: Option<ImageBitmap>) {
        if let Some(u) = self.urls.remove(&id) {
            let _ = Url::revoke_object_url(&u);
        }
        self.images.remove(&id);
        self.blobs.insert(id, b);
        if let Some(i) = bmp {
            self.sizes.insert(id, (i.width() as f64, i.height() as f64));
            self.bitmaps.insert(id, i);
        }
    }
    pub fn url(&mut self, id: Id) -> Option<String> {
        if let Some(u) = self.urls.get(&id) {
            return Some(u.clone());
        }
        let u = Url::create_object_url_with_blob(self.blobs.get(&id)?).ok()?;
        self.urls.insert(id, u.clone());
        Some(u)
    }
    /// Pausa y libera los videos que ya no se ven.
    pub fn sweep(&mut self) {
        let t = now();
        self.vids.retain(|_, v| {
            if t - v.used > 120. {
                let _ = v.el.pause();
            }
            if t - v.used > 6000. {
                v.el.set_src("");
                v.el.load();
                return false;
            }
            true
        });
    }
    pub fn pause_all(&mut self) {
        for v in self.vids.values() {
            let _ = v.el.pause();
        }
    }
    pub fn reset(&mut self) {
        for (_, v) in self.vids.drain() {
            let _ = v.el.pause();
            v.el.set_src("");
        }
        for (_, u) in self.urls.drain() {
            let _ = Url::revoke_object_url(&u);
        }
        for (_, b) in self.bitmaps.drain() {
            b.close();
        }
        for (_, t) in self.thumbs.drain() {
            t.iter().for_each(|b| b.1.close());
        }
        self.blobs.clear();
        self.images.clear();
        self.sizes.clear();
        self.thumb_busy.clear();
        self.ras.clear();
    }

    fn video(&mut self, gpu: &Gpu, l: &Layer, id: Id, ms: f64) -> Option<MediaTex> {
        if self.vids.get(&l.id).is_some_and(|v| v.media != id) {
            self.vids.remove(&l.id);
        }
        if !self.vids.contains_key(&l.id) {
            let url = self.url(id)?;
            let el: HtmlVideoElement = doc().create_element("video").ok()?.unchecked_into();
            el.set_muted(true);
            let _ = el.set_attribute("playsinline", "");
            el.set_preload("auto");
            el.set_src(&url);
            for ev in ["seeked", "loadeddata", "canplay"] {
                listen(&el, ev, |_| crate::state::wake_preview());
            }
            self.vids.insert(l.id, Vid { el, media: id, tex: None, ver: 0, shown: -1., used: 0. });
        }
        let playing = self.playing && !l.clip.reverse && !l.clip.remap.animated() && l.clip.speed <= 8.;
        let v = self.vids.get_mut(&l.id)?;
        v.used = now();
        let want = (ms / 1000.).min((v.el.duration() - 0.001).max(0.));
        let ready = v.el.ready_state() >= 2;
        if want.is_finite() && v.el.ready_state() >= 1 {
            let d = (v.el.current_time() - want).abs();
            if playing {
                v.el.set_playback_rate(l.clip.speed.clamp(0.0625, 16.));
                if d > 0.18 * l.clip.speed.max(1.) && !v.el.seeking() {
                    v.el.set_current_time(want);
                }
                if v.el.paused() {
                    if let Ok(p) = v.el.play() {
                        spawn(async move {
                            let _ = wait(p).await;
                        });
                    }
                }
            } else {
                if !v.el.paused() {
                    let _ = v.el.pause();
                }
                if d > 0.008 && !v.el.seeking() {
                    v.el.set_current_time(want);
                }
            }
        }
        let cur = v.el.current_time();
        let (w, h) = (v.el.video_width(), v.el.video_height());
        if ready && w > 0 && !v.el.seeking() && (cur != v.shown || v.tex.is_none()) {
            v.tex = Some(upload(gpu, wgpu::ExternalImageSource::HTMLVideoElement(v.el.clone()), w, h, v.tex.take()));
            v.ver += 1;
            v.shown = cur;
        }
        if !playing && (v.el.seeking() || !ready) {
            self.pending = true;
        }
        let tex = v.tex.clone()?;
        Some(MediaTex { tex, w: w as f64, h: h as f64, rotation: 0., version: v.ver })
    }
}

impl Source for MediaBank {
    fn media(&mut self, gpu: &Gpu, l: &Layer, id: Id, ms: f64) -> Option<MediaTex> {
        if let Some(t) = self.images.get(&id) {
            let (w, h) = *self.sizes.get(&id)?;
            return Some(MediaTex { tex: t.clone(), w, h, rotation: 0., version: id });
        }
        if let Some(b) = self.bitmaps.get(&id) {
            let t = upload(gpu, wgpu::ExternalImageSource::ImageBitmap(b.clone()), b.width(), b.height(), None);
            self.images.insert(id, t);
            return self.media(gpu, l, id, ms);
        }
        self.blobs.contains_key(&id).then(|| self.video(gpu, l, id, ms)).flatten()
    }
    fn raster(&mut self, gpu: &Gpu, l: &Layer, t: f64, d: f64, what: Raster) -> Option<(TexRef, Rect)> {
        self.ras.draw(gpu, l, t, d, what)
    }
    fn measure(&mut self, l: &Layer, t: f64) -> [f64; 2] {
        self.ras.measure(l, t)
    }
}

/// Decodifica una imagen y limita su lado mayor para no agotar la memoria.
pub async fn image(b: &Blob, max: u32) -> Result<ImageBitmap, String> {
    let bmp: Option<ImageBitmap> = match win().create_image_bitmap_with_blob(b) {
        Ok(p) => wait(p).await.ok().map(|v| v.unchecked_into()),
        Err(_) => None,
    };
    let (w, h, src): (f64, f64, wasm_bindgen::JsValue) = if let Some(b) = &bmp {
        (b.width() as f64, b.height() as f64, b.clone().into())
    } else {
        // SVG y otros formatos: pasan por un elemento de imagen.
        let url = Url::create_object_url_with_blob(b).map_err(err)?;
        let im = HtmlImageElement::new().map_err(err)?;
        im.set_src(&url);
        let r = wait(im.decode()).await;
        let _ = Url::revoke_object_url(&url);
        r.map_err(|_| "No se pudo leer la imagen".to_string())?;
        let (w, h) = (im.natural_width().max(1) as f64, im.natural_height().max(1) as f64);
        let k = (1600. / w.max(h)).max(1.);
        (w * k, h * k, im.into())
    };
    let k = (max as f64 / w.max(h)).min(1.);
    let bmp = match bmp {
        Some(b) if k >= 1. => return Ok(b),
        b => b,
    };
    let (cw, ch) = ((w * k).round().max(1.), (h * k).round().max(1.));
    let c = OffscreenCanvas::new(cw as u32, ch as u32).map_err(err)?;
    let x: web_sys::CanvasRenderingContext2d =
        c.get_context("2d").map_err(err)?.ok_or("Canvas 2D")?.unchecked_into();
    set(&x, "imageSmoothingQuality", "high");
    call_draw(&x, &src, cw, ch);
    if let Some(b) = bmp {
        b.close();
    }
    c.transfer_to_image_bitmap().map_err(err)
}
fn set(x: &wasm_bindgen::JsValue, k: &str, v: &str) {
    put(x, k, &v.into());
}
/// `drawImage` genérico: acepta cualquier origen de imagen.
pub fn call_draw(x: &wasm_bindgen::JsValue, src: &wasm_bindgen::JsValue, w: f64, h: f64) {
    if let Ok(f) = get(x, "drawImage").dyn_into::<js_sys::Function>() {
        let a = js_sys::Array::of5(src, &0.into(), &0.into(), &w.into(), &h.into());
        let _ = f.apply(x, &a);
    }
}

pub struct Probe {
    pub w: f64,
    pub h: f64,
    pub dur: f64,
    pub bitmap: Option<ImageBitmap>,
}

pub fn guess_kind(mime: &str, name: &str) -> Option<MediaKind> {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if mime.starts_with("image/") || matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "avif" | "bmp") {
        Some(MediaKind::Image)
    } else if mime.starts_with("video/") || matches!(ext.as_str(), "mp4" | "mov" | "webm" | "mkv" | "m4v" | "3gp") {
        Some(MediaKind::Video)
    } else if mime.starts_with("audio/") || matches!(ext.as_str(), "mp3" | "wav" | "ogg" | "m4a" | "aac" | "flac" | "opus") {
        Some(MediaKind::Audio)
    } else {
        None
    }
}

pub async fn video_element(url: &str) -> Result<HtmlVideoElement, String> {
    let v: HtmlVideoElement = doc().create_element("video").map_err(err)?.unchecked_into();
    v.set_muted(true);
    let _ = v.set_attribute("playsinline", "");
    v.set_preload("auto");
    v.set_src(url);
    event(&v, "loadeddata", "error", 20_000)
        .await
        .map_err(|_| "El navegador no puede reproducir este video (códec no compatible)".to_string())?;
    Ok(v)
}

pub async fn probe(b: &Blob, kind: MediaKind) -> Result<Probe, String> {
    match kind {
        MediaKind::Image => {
            let i = image(b, 4096).await?;
            Ok(Probe { w: i.width() as f64, h: i.height() as f64, dur: 0., bitmap: Some(i) })
        }
        MediaKind::Video => {
            let u = Url::create_object_url_with_blob(b).map_err(err)?;
            let v = video_element(&u).await;
            let r = match &v {
                Ok(v) => {
                    let mut d = v.duration();
                    if !d.is_finite() {
                        // WebM grabado sin duración: se descubre buscando el final.
                        v.set_current_time(1e7);
                        let _ = event(v, "seeked", "error", 8000).await;
                        d = v.duration();
                        if !d.is_finite() {
                            d = v.current_time();
                        }
                    }
                    let (w, h) = (v.video_width() as f64, v.video_height() as f64);
                    if w < 1. {
                        Err("El archivo no contiene una pista de video compatible".into())
                    } else {
                        Ok(Probe { w, h, dur: d * 1000., bitmap: None })
                    }
                }
                Err(e) => Err(e.clone()),
            };
            if let Ok(v) = v {
                v.set_src("");
            }
            let _ = Url::revoke_object_url(&u);
            r
        }
        MediaKind::Audio => Ok(Probe { w: 0., h: 0., dur: 0., bitmap: None }),
    }
}

/// Genera miniaturas para la línea de tiempo.
pub async fn thumbs(b: Blob, kind: MediaKind) -> Vec<(f64, ImageBitmap)> {
    let mut out = vec![];
    if kind == MediaKind::Image {
        if let Ok(i) = image(&b, 96).await {
            out.push((0., i));
        }
        return out;
    }
    let Ok(u) = Url::create_object_url_with_blob(&b) else { return out };
    if let Ok(v) = video_element(&u).await {
        let d = v.duration();
        let (w, h) = (v.video_width() as f64, v.video_height() as f64);
        let k = 64. / h.max(1.);
        let n = if d.is_finite() { (d / 1.5).ceil().clamp(1., 24.) as usize } else { 1 };
        for i in 0..n {
            let t = d * (i as f64 + 0.3) / n as f64;
            if t.is_finite() {
                v.set_current_time(t);
                if event(&v, "seeked", "error", 4000).await.is_err() {
                    break;
                }
            }
            let Ok(c) = OffscreenCanvas::new((w * k).max(1.) as u32, 64) else { break };
            if let Ok(Some(x)) = c.get_context("2d") {
                call_draw(&x, &v, (w * k).max(1.), 64.);
            }
            if let Ok(b) = c.transfer_to_image_bitmap() {
                out.push((t * 1000., b));
            }
        }
        v.set_src("");
    }
    let _ = Url::revoke_object_url(&u);
    out
}
