//! Exportación en un Web Worker: render, decodificación y codificación fuera
//! del hilo de la interfaz. GIF y PNG se comprimen en un grupo de workers.

use crate::dom::*;
use crate::gfx::{Gfx, Target};
use crate::raster::{upload, Rasterizer};
use crate::fonts;
use js_sys::{Array, Float32Array, Uint8Array};
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use vaiven_core::*;
use vaiven_media::{gif, mp4demux, mp4mux, png, zip};
use vaiven_render::gpu::Rect;
use vaiven_render::{wgpu, Gpu, MediaTex, Quality, Raster, Source, TexRef};
use wasm_bindgen::{prelude::*, JsCast};
use web_sys::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Format {
    Mp4,
    Gif,
    Png,
    Frames,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Opts {
    pub format: Format,
    pub w: u32,
    pub h: u32,
    pub fps: f64,
    pub from: f64,
    pub to: f64,
    /// Bits por segundo de video.
    pub bitrate: f64,
    pub codec: String,
    pub audio_codec: String,
    pub dither: bool,
    pub transparent: bool,
    pub gl: bool,
    pub threads: u32,
}

thread_local! {
    static STOP: Cell<bool> = const { Cell::new(false) };
    /// Respuestas de la ventana a peticiones de fotogramas.
    static REPLIES: RefCell<HashMap<u32, JsValue>> = RefCell::new(HashMap::new());
}

fn scope() -> DedicatedWorkerGlobalScope {
    js_sys::global().unchecked_into()
}
fn post(kv: &[(&str, JsValue)]) {
    let _ = scope().post_message(&obj(kv));
}
fn cancelled() -> Result<(), String> {
    if STOP.with(|s| s.get()) {
        Err("cancelado".into())
    } else {
        Ok(())
    }
}

pub fn message(d: JsValue) {
    match get(&d, "cmd").as_string().as_deref() {
        Some("start") => {
            STOP.with(|s| s.set(false));
            spawn(async move {
                match run(d).await {
                    Ok(()) => {}
                    Err(e) => post(&[("ev", "error".into()), ("msg", e.into())]),
                }
            });
        }
        Some("stop") => STOP.with(|s| s.set(true)),
        Some("frame") => {
            let k = get(&d, "key").as_f64().unwrap_or(0.) as u32;
            REPLIES.with(|r| r.borrow_mut().insert(k, get(&d, "bmp")));
        }
        Some("encode") => encode_job(&d),
        _ => {}
    }
}

/// Tarea de un worker auxiliar: comprime un fotograma.
fn encode_job(d: &JsValue) {
    let n = |k: &str| get(d, k).as_f64().unwrap_or(0.);
    let px = Uint8Array::new(&get(d, "px")).to_vec();
    let (w, h) = (n("w") as u32, n("h") as u32);
    let out = if n("gif") > 0. {
        let o = gif::GifFrameOpts {
            width: w as u16,
            height: h as u16,
            delay_cs: n("delay") as u16,
            dither: n("dither") > 0.,
            transparent: n("alpha") > 0.,
        };
        gif::encode_frame(&px, &o)
    } else {
        png::encode_rgba(&px, w, h, 2)
    };
    let a = Uint8Array::from(out.as_slice());
    let t = Array::of1(&a.buffer());
    let _ = scope().post_message_with_transfer(&obj(&[("i", n("i").into()), ("out", a.clone().into())]), &t);
}

// ------------------------------------------------------------ decodificador

type Frames = Rc<RefCell<VecDeque<VideoFrame>>>;

/// Decodifica un MP4/MOV fotograma a fotograma sin cargar el archivo entero.
struct Decoder {
    blob: Blob,
    track: mp4demux::Track,
    dec: VideoDecoder,
    cfg: VideoDecoderConfig,
    out: Frames,
    failed: Rc<Cell<bool>>,
    next: usize,
    flushed: bool,
    cur: Option<VideoFrame>,
    /// Marcas de tiempo de presentación ordenadas.
    pts: Vec<i64>,
    window: (u64, Vec<u8>),
}

async fn slice(b: &Blob, at: u64, len: u64) -> Result<Vec<u8>, String> {
    let s = b.slice_with_f64_and_f64(at as f64, (at + len) as f64).map_err(err)?;
    Ok(Uint8Array::new(&wait(s.array_buffer()).await?).to_vec())
}

impl Decoder {
    async fn open(blob: Blob) -> Result<Decoder, String> {
        let size = blob.size() as u64;
        let mut at = 0u64;
        let mut movie = None;
        let mut moofs = vec![];
        while at + 8 <= size {
            let h = slice(&blob, at, 16.min(size - at)).await?;
            let (ty, _, total) = mp4demux::top_box(&h, size - at)?;
            match &ty {
                b"moov" => movie = Some(mp4demux::parse_moov(&slice(&blob, at, total).await?)?),
                b"moof" => moofs.push((at, total)),
                _ => {}
            }
            at += total.max(8);
        }
        let mut movie = movie.ok_or("sin índice")?;
        for (o, t) in moofs {
            mp4demux::parse_moof(&mut movie, &slice(&blob, o, t).await?, o)?;
        }
        let track = movie
            .tracks
            .into_iter()
            .find(|t| t.kind == mp4demux::TrackKind::Video && !t.samples.is_empty())
            .ok_or("sin video")?;
        let cfg = VideoDecoderConfig::new(&track.codec);
        cfg.set_coded_width(track.width);
        cfg.set_coded_height(track.height);
        if !track.description.is_empty() {
            cfg.set_description(&Uint8Array::from(track.description.as_slice()));
        }
        let ok = wait(VideoDecoder::is_config_supported(&cfg)).await?;
        if get(&ok, "supported").as_bool() != Some(true) {
            return Err("códec no compatible".into());
        }
        let out: Frames = Rc::default();
        let failed = Rc::new(Cell::new(false));
        let (o2, f2) = (out.clone(), failed.clone());
        let on = Closure::<dyn FnMut(JsValue)>::new(move |f: JsValue| o2.borrow_mut().push_back(f.unchecked_into())).into_js_value();
        let bad = Closure::<dyn FnMut(JsValue)>::new(move |_| f2.set(true)).into_js_value();
        let dec = VideoDecoder::new(&VideoDecoderInit::new(bad.unchecked_ref(), on.unchecked_ref())).map_err(err)?;
        dec.configure(&cfg).map_err(err)?;
        let mut pts: Vec<i64> = track.samples.iter().map(|s| s.pts_us).collect();
        pts.sort_unstable();
        Ok(Decoder { blob, track, dec, cfg, out, failed, next: 0, flushed: false, cur: None, pts, window: (0, vec![]) })
    }

    async fn feed(&mut self) -> Result<(), String> {
        let s = &self.track.samples[self.next];
        let (o, n) = (s.offset, s.size as u64);
        let (wo, wl) = (self.window.0, self.window.1.len() as u64);
        if o < wo || o + n > wo + wl {
            let len = n.max(3 << 20).min((self.blob.size() as u64).saturating_sub(o));
            self.window = (o, slice(&self.blob, o, len).await?);
        }
        let i = (o - self.window.0) as usize;
        let d = self.window.1.get(i..i + n as usize).ok_or("archivo truncado")?;
        let s = &self.track.samples[self.next];
        let ty = if s.key { EncodedVideoChunkType::Key } else { EncodedVideoChunkType::Delta };
        let init = EncodedVideoChunkInit::new_with_u8_array(&Uint8Array::from(d), s.pts_us as i32, ty);
        put(&init, "timestamp", &(s.pts_us as f64).into());
        put(&init, "duration", &(s.dur_us as f64).into());
        self.dec.decode(&EncodedVideoChunk::new(&init).map_err(err)?).map_err(err)?;
        self.next += 1;
        Ok(())
    }

    fn seek(&mut self, pts: i64) -> Result<(), String> {
        let smp = &self.track.samples;
        let i = smp.iter().position(|s| s.pts_us == pts).unwrap_or(0);
        let k = smp[..=i].iter().rposition(|s| s.key).unwrap_or(0);
        self.dec.reset().map_err(err)?;
        self.dec.configure(&self.cfg).map_err(err)?;
        for f in self.out.borrow_mut().drain(..) {
            f.close();
        }
        self.next = k;
        self.flushed = false;
        Ok(())
    }

    /// Avanza hasta el fotograma visible en `ms`. `true` si cambió.
    async fn advance(&mut self, ms: f64) -> Result<bool, String> {
        let t = (ms * 1000.) as i64 + 500;
        let i = self.pts.partition_point(|p| *p <= t).saturating_sub(1);
        let want = self.pts[i];
        let ts = |f: &VideoFrame| f.timestamp();
        let have = self.cur.as_ref().map(|f| ts(f) as i64);
        if have == Some(want) {
            return Ok(false);
        }
        // Retroceso, o salto más allá del siguiente fotograma clave.
        let smp = &self.track.samples;
        let wi = smp.iter().position(|s| s.pts_us == want).unwrap_or(0);
        let key = smp[..=wi].iter().rposition(|s| s.key).unwrap_or(0);
        if have.is_some_and(|h| h > want) || key > self.next + 2 || self.flushed && self.out.borrow().iter().all(|f| (ts(f) as i64) < want) {
            self.seek(want)?;
        }
        let t0 = now();
        loop {
            if self.failed.get() {
                return Err("error al decodificar el video".into());
            }
            let mut passed = false;
            loop {
                let Some(f) = self.out.borrow_mut().pop_front() else { break };
                if ts(&f) as i64 > want {
                    self.out.borrow_mut().push_front(f);
                    passed = true;
                    break;
                }
                let hit = ts(&f) as i64 == want;
                if let Some(o) = self.cur.replace(f) {
                    o.close();
                }
                if hit {
                    return Ok(true);
                }
            }
            // Si el fotograma exacto no existe, vale el anterior más cercano.
            if passed && self.cur.is_some() {
                return Ok(true);
            }
            if self.next < self.track.samples.len() {
                if self.dec.decode_queue_size() < 8 && self.out.borrow().len() < 4 {
                    self.feed().await?;
                } else {
                    sleep(1).await;
                }
            } else if !self.flushed {
                self.flushed = true;
                wait(self.dec.flush()).await?;
            } else if self.out.borrow().is_empty() {
                return Ok(self.cur.is_some());
            }
            if now() - t0 > 15_000. {
                return Err("el decodificador no responde".into());
            }
        }
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        if let Some(f) = self.cur.take() {
            f.close();
        }
        for f in self.out.borrow_mut().drain(..) {
            f.close();
        }
        let _ = self.dec.close();
    }
}

// --------------------------------------------------------------- recursos

enum Feed {
    Fast(Box<Decoder>),
    /// La ventana busca en un elemento <video> y envía la imagen.
    Slow,
}
struct Slot {
    feed: Feed,
    tex: Option<(TexRef, f64, f64, f64)>,
    ver: u64,
    at: f64,
}
struct Bank {
    blobs: HashMap<Id, (Blob, MediaKind)>,
    images: HashMap<Id, (TexRef, f64, f64)>,
    slots: HashMap<Id, Slot>,
    ras: Rasterizer,
    gl: bool,
    req: u32,
}

impl Bank {
    /// Prepara todos los medios visibles en `t` antes de renderizar.
    async fn prepare(&mut self, gpu: &Gpu, p: &Project, t: f64) -> Result<(), String> {
        let mut need = vec![];
        fn walk(p: &Project, ls: &[Layer], t: f64, out: &mut Vec<(Id, Id, f64)>) {
            for l in ls.iter().filter(|l| !l.hidden && l.visual() && l.active(t)) {
                let lt = t - l.start;
                if let Kind::Group(g) = &l.kind {
                    walk(p, &g.layers, lt, out);
                } else if let Some(m) = l.media() {
                    out.push((l.id, m, l.clip.media_time(lt, l.dur(), p.media_dur(Some(m)))));
                }
            }
        }
        walk(p, &p.layers, t, &mut need);
        let live: Vec<Id> = need.iter().map(|n| n.0).collect();
        self.slots.retain(|k, _| live.contains(k));
        for (lid, mid, ms) in need {
            let Some((blob, kind)) = self.blobs.get(&mid).cloned() else { continue };
            if kind == MediaKind::Image {
                if !self.images.contains_key(&mid) {
                    let b: ImageBitmap = self.ask(mid, -1.).await?.unchecked_into();
                    let (w, h) = (b.width(), b.height());
                    let t = upload(gpu, wgpu::ExternalImageSource::ImageBitmap(b.clone()), w, h, None);
                    gpu.flush();
                    b.close();
                    self.images.insert(mid, (t, w as f64, h as f64));
                }
                continue;
            }
            if !self.slots.contains_key(&lid) {
                let feed = match Decoder::open(blob).await {
                    Ok(d) => Feed::Fast(Box::new(d)),
                    Err(_) => Feed::Slow,
                };
                self.slots.insert(lid, Slot { feed, tex: None, ver: 0, at: -1. });
            }
            let Some(mut s) = self.slots.remove(&lid) else { continue };
            if let Feed::Fast(d) = &mut s.feed {
                match d.advance(ms).await {
                    Ok(true) => {
                        if let Some(f) = &d.cur {
                            let (w, h) = (f.display_width(), f.display_height());
                            let old = s.tex.take().map(|t| t.0);
                            let tex = if self.gl {
                                let g: WorkerGlobalScope = js_sys::global().unchecked_into();
                                let b: ImageBitmap = wait(g.create_image_bitmap_with_video_frame(f).map_err(err)?).await?.unchecked_into();
                                let t = upload(gpu, wgpu::ExternalImageSource::ImageBitmap(b.clone()), b.width(), b.height(), old);
                                gpu.flush();
                                b.close();
                                t
                            } else {
                                upload(gpu, wgpu::ExternalImageSource::VideoFrame(f.unchecked_ref::<JsValue>().clone().unchecked_into()), w, h, old)
                            };
                            let r = d.track.rotation;
                            let (w, h) = if r % 180 == 90 { (h, w) } else { (w, h) };
                            s.tex = Some((tex, w as f64, h as f64, r as f64));
                            s.ver += 1;
                        }
                    }
                    Ok(false) => {}
                    Err(_) => s.feed = Feed::Slow,
                }
            }
            if matches!(s.feed, Feed::Slow) && (s.at - ms).abs() > 0.5 {
                let b: ImageBitmap = self.ask(mid, ms).await?.unchecked_into();
                let t = upload(gpu, wgpu::ExternalImageSource::ImageBitmap(b.clone()), b.width(), b.height(), s.tex.take().map(|t| t.0));
                gpu.flush();
                s.tex = Some((t, b.width() as f64, b.height() as f64, 0.));
                b.close();
                s.ver += 1;
                s.at = ms;
            }
            self.slots.insert(lid, s);
        }
        Ok(())
    }
    async fn ask(&mut self, id: Id, ms: f64) -> Result<JsValue, String> {
        self.req += 1;
        let k = self.req;
        post(&[("ev", "need".into()), ("key", k.into()), ("id", (id as f64).into()), ("ms", ms.into())]);
        let t0 = now();
        while now() - t0 < 30_000. {
            cancelled()?;
            if let Some(v) = REPLIES.with(|r| r.borrow_mut().remove(&k)) {
                return if v.is_object() { Ok(v) } else { Err("No se pudo leer uno de los archivos del proyecto".into()) };
            }
            sleep(1).await;
        }
        Err("Un archivo tardó demasiado en cargarse".into())
    }
}
impl Source for Bank {
    fn media(&mut self, _: &Gpu, l: &Layer, id: Id, _: f64) -> Option<MediaTex> {
        if let Some((t, w, h)) = self.images.get(&id) {
            return Some(MediaTex { tex: t.clone(), w: *w, h: *h, rotation: 0., version: id });
        }
        let s = self.slots.get(&l.id)?;
        let (t, w, h, r) = s.tex.as_ref()?;
        Some(MediaTex { tex: t.clone(), w: *w, h: *h, rotation: *r, version: s.ver })
    }
    fn raster(&mut self, gpu: &Gpu, l: &Layer, t: f64, d: f64, w: Raster) -> Option<(TexRef, Rect)> {
        self.ras.draw(gpu, l, t, d, w)
    }
    fn measure(&mut self, l: &Layer, t: f64) -> [f64; 2] {
        self.ras.measure(l, t)
    }
}

// ------------------------------------------------------- grupo de compresión

struct Pool {
    workers: Vec<(Worker, Rc<Cell<u32>>)>,
    done: Rc<RefCell<HashMap<u32, Vec<u8>>>>,
}
impl Pool {
    fn new(n: u32) -> Pool {
        let done: Rc<RefCell<HashMap<u32, Vec<u8>>>> = Rc::default();
        let mut workers = vec![];
        for _ in 0..n {
            let o = WorkerOptions::new();
            o.set_type(WorkerType::Module);
            let Ok(w) = Worker::new_with_options("/worker.js", &o) else { break };
            let _ = w.post_message(&obj(&[("cmd", "init".into()), ("module", wasm_bindgen::module())]));
            let load = Rc::new(Cell::new(0u32));
            let (d, l) = (done.clone(), load.clone());
            let cb = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
                let m = e.data();
                let i = get(&m, "i").as_f64().unwrap_or(0.) as u32;
                d.borrow_mut().insert(i, Uint8Array::new(&get(&m, "out")).to_vec());
                l.set(l.get().saturating_sub(1));
            });
            w.set_onmessage(Some(cb.as_ref().unchecked_ref()));
            cb.forget();
            workers.push((w, load));
        }
        Pool { workers, done }
    }
    /// Envía un fotograma al worker menos cargado; espera si todos están llenos.
    async fn push(&self, i: u32, px: Vec<u8>, o: &Opts, delay: u32) -> Result<(), String> {
        let is_gif = o.format == Format::Gif;
        if self.workers.is_empty() {
            let out = if is_gif {
                let f = gif::GifFrameOpts { width: o.w as u16, height: o.h as u16, delay_cs: delay as u16, dither: o.dither, transparent: o.transparent };
                gif::encode_frame(&px, &f)
            } else {
                png::encode_rgba(&px, o.w, o.h, 2)
            };
            self.done.borrow_mut().insert(i, out);
            return Ok(());
        }
        loop {
            cancelled()?;
            if let Some((w, l)) = self.workers.iter().min_by_key(|w| w.1.get()).filter(|w| w.1.get() < 2) {
                let a = Uint8Array::from(px.as_slice());
                let n = |b: bool| JsValue::from(b as u32);
                let m = obj(&[
                    ("cmd", "encode".into()),
                    ("i", i.into()),
                    ("px", a.clone().into()),
                    ("w", o.w.into()),
                    ("h", o.h.into()),
                    ("gif", n(is_gif)),
                    ("delay", delay.into()),
                    ("dither", n(o.dither)),
                    ("alpha", n(o.transparent)),
                ]);
                l.set(l.get() + 1);
                return w.post_message_with_transfer(&m, &Array::of1(&a.buffer())).map_err(err);
            }
            sleep(2).await;
        }
    }
    async fn drain(&self, n: u32) -> Result<Vec<Vec<u8>>, String> {
        let t0 = now();
        while (self.done.borrow().len() as u32) < n {
            cancelled()?;
            if now() - t0 > 120_000. {
                return Err("La compresión se detuvo".into());
            }
            sleep(4).await;
        }
        let mut d = self.done.borrow_mut();
        Ok((0..n).filter_map(|i| d.remove(&i)).collect())
    }
}
impl Drop for Pool {
    fn drop(&mut self) {
        self.workers.iter().for_each(|w| w.0.terminate());
    }
}

// ---------------------------------------------------------------- proceso

async fn run(d: JsValue) -> Result<(), String> {
    let s = |k: &str| get(&d, k).as_string().unwrap_or_default();
    let p: Project = serde_json::from_str(&s("project")).map_err(|e| e.to_string())?;
    let o: Opts = serde_json::from_str(&s("opts")).map_err(|e| e.to_string())?;
    for f in Array::from(&get(&d, "fonts")).iter() {
        if let Ok(b) = get(&f, "blob").dyn_into::<Blob>() {
            fonts::add_custom(&get(&f, "name").as_string().unwrap_or_default(), b);
        }
    }
    for f in fonts::used(&p) {
        fonts::load(f).await;
    }
    fonts::load("Inter".into()).await;
    let canvas = OffscreenCanvas::new(2, 2).map_err(err)?;
    let mut g = Gfx::new(Target::Offscreen(canvas.clone()), o.gl).await?;
    let mut bank = Bank {
        blobs: HashMap::new(),
        images: HashMap::new(),
        slots: HashMap::new(),
        ras: Rasterizer::new()?,
        gl: g.backend() != "WebGPU",
        req: 0,
    };
    for m in Array::from(&get(&d, "media")).iter() {
        let id = get(&m, "id").as_f64().unwrap_or(0.) as Id;
        if let (Ok(b), Some(k)) = (get(&m, "blob").dyn_into::<Blob>(), p.media(id).map(|m| m.kind)) {
            bank.blobs.insert(id, (b, k));
        }
    }
    let n = match o.format {
        Format::Png => 1,
        _ => ((o.to - o.from) / 1000. * o.fps).round().max(1.) as u32,
    };
    let solid = o.format == Format::Mp4 || !o.transparent;
    let bg = if solid { Some([p.bg[0], p.bg[1], p.bg[2], if o.format == Format::Mp4 { 1. } else { p.bg[3] }]) } else { None };
    let q = Quality { density: o.w as f64 / p.w, blur_samples: 16 };
    let scene = Scene { layers: &p.layers, w: p.w, h: p.h };
    let t0 = now();
    let mut told = 0.;
    let mut tell = |i: u32| {
        if now() - told > 120. || i == n {
            told = now();
            post(&[("ev", "progress".into()), ("i", i.into()), ("n", n.into()), ("ms", (now() - t0).into())]);
        }
    };
    if o.format == Format::Mp4 {
        return video(&d, &p, &o, n, &mut g, &canvas, &mut bank, &scene, bg, q, &mut tell).await;
    }
    let pool = Pool::new(if o.format == Format::Png { 0 } else { o.threads });
    // Los GIF miden en centésimas: acumula el error para no desfasar.
    let cs = |i: u32| (i as f64 * 100. / o.fps).round() as u32;
    for i in 0..n {
        cancelled()?;
        let t = o.from + i as f64 * 1000. / o.fps + 0.01;
        bank.prepare(&g.r.gpu, &p, t).await?;
        let tex = g.r.render(&p, &scene, t, bg, q, &mut bank);
        let px = g.read(&tex).await?;
        let px = fit(px, tex.w, tex.h, o.w, o.h);
        pool.push(i, px, &o, (cs(i + 1) - cs(i)).max(2)).await?;
        tell(i);
    }
    let frames = pool.drain(n).await?;
    let (parts, mime, ext) = match o.format {
        Format::Gif => {
            let mut v = vec![gif::header(o.w as u16, o.h as u16, 0)];
            v.extend(frames);
            v.push(gif::trailer());
            (v, "image/gif", "gif")
        }
        Format::Png => (frames, "image/png", "png"),
        _ => {
            let mut z = zip::ZipWriter::new();
            for (i, f) in frames.iter().enumerate() {
                z.add(&format!("fotograma_{:05}.png", i + 1), f);
            }
            (z.finish(), "application/zip", "zip")
        }
    };
    tell(n);
    finish(parts, mime, ext)
}

fn finish(parts: Vec<Vec<u8>>, mime: &str, ext: &str) -> Result<(), String> {
    let a = Array::new();
    for p in parts {
        a.push(&Uint8Array::from(p.as_slice()));
    }
    let bo = BlobPropertyBag::new();
    bo.set_type(mime);
    let b = Blob::new_with_u8_array_sequence_and_options(&a, &bo).map_err(err)?;
    post(&[("ev", "done".into()), ("blob", b.into()), ("ext", ext.into())]);
    Ok(())
}

/// Recorta o completa filas si el redondeo difiere en un píxel.
fn fit(px: Vec<u8>, w: u32, h: u32, ow: u32, oh: u32) -> Vec<u8> {
    if (w, h) == (ow, oh) {
        return px;
    }
    let mut v = vec![0; (ow * oh * 4) as usize];
    for y in 0..oh {
        let sy = y.min(h - 1);
        for x in 0..ow {
            let (s, d) = (((sy * w + x.min(w - 1)) * 4) as usize, ((y * ow + x) * 4) as usize);
            v[d..d + 4].copy_from_slice(&px[s..s + 4]);
        }
    }
    v
}

#[allow(clippy::too_many_arguments)]
async fn video(
    d: &JsValue,
    p: &Project,
    o: &Opts,
    n: u32,
    g: &mut Gfx,
    canvas: &OffscreenCanvas,
    bank: &mut Bank,
    scene: &Scene<'_>,
    bg: Option<[f64; 4]>,
    q: Quality,
    tell: &mut dyn FnMut(u32),
) -> Result<(), String> {
    // La cadencia se expresa como fracción para no acumular deriva.
    let (num, den) = if (o.fps - o.fps.round()).abs() < 1e-6 { (o.fps.round() as u32, 1) } else { ((o.fps * 1001.).round() as u32, 1001) };
    let rate = 48_000u32;
    let (left, right) = (get(d, "left"), get(d, "right"));
    let sound = left.is_object() && !o.audio_codec.is_empty();
    let mux = Rc::new(RefCell::new(mp4mux::Muxer::new(
        Some(mp4mux::VideoCfg { codec: o.codec.clone(), width: o.w, height: o.h, fps_num: num, fps_den: den, description: vec![] }),
        sound.then(|| mp4mux::AudioCfg { codec: o.audio_codec.clone(), sample_rate: rate, channels: 2, description: vec![] }),
    )));
    let fail: Rc<RefCell<Option<String>>> = Rc::default();
    let bad = || {
        let f = fail.clone();
        Closure::<dyn FnMut(JsValue)>::new(move |e: JsValue| *f.borrow_mut() = Some(format!("Codificador: {}", err(e)))).into_js_value()
    };
    let fd = 1e6 / o.fps;
    let m = mux.clone();
    let out = Closure::<dyn FnMut(JsValue, JsValue)>::new(move |c: JsValue, meta: JsValue| {
        let c: EncodedVideoChunk = c.unchecked_into();
        let cfg = get(&get(&meta, "decoderConfig"), "description");
        let mut m = m.borrow_mut();
        if cfg.is_object() {
            m.set_video_description(&bytes(&cfg));
        }
        let a = Uint8Array::new_with_length(c.byte_length());
        let _ = c.copy_to_with_u8_array(&a);
        m.add_video(&a.to_vec(), c.timestamp() as i64, fd as i64, c.type_() == EncodedVideoChunkType::Key);
    })
    .into_js_value();
    let enc = VideoEncoder::new(&VideoEncoderInit::new(bad().unchecked_ref(), out.unchecked_ref())).map_err(err)?;
    enc.configure(&video_config(o)).map_err(err)?;
    let every = (o.fps * 2.).round().max(1.) as u32;
    let chk = |f: &Rc<RefCell<Option<String>>>| f.borrow_mut().take().map_or(Ok(()), Err);
    g.resize(o.w, o.h);
    for i in 0..n {
        let r: Result<(), String> = async {
            cancelled()?;
            chk(&fail)?;
            let t = o.from + i as f64 * 1000. / o.fps + 0.01;
            bank.prepare(&g.r.gpu, p, t).await?;
            let tex = g.r.render(p, scene, t, bg, q, bank);
            if !g.show(&tex) && !g.show(&tex) {
                return Err("No se pudo presentar el fotograma".into());
            }
            let vi = VideoFrameInit::new();
            put(&vi, "timestamp", &(i as f64 * fd).round().into());
            put(&vi, "duration", &fd.round().into());
            put(&vi, "alpha", &"discard".into());
            let f = VideoFrame::new_with_offscreen_canvas_and_video_frame_init(canvas, &vi).map_err(err)?;
            let eo = VideoEncoderEncodeOptions::new();
            eo.set_key_frame(i % every == 0);
            let e = enc.encode_with_options(&f, &eo).map_err(err);
            f.close();
            e?;
            // Contrapresión: limita los fotogramas en vuelo y la memoria.
            while enc.encode_queue_size() > 4 {
                cancelled()?;
                chk(&fail)?;
                sleep(1).await;
            }
            Ok(())
        }
        .await;
        if let Err(e) = r {
            let _ = enc.close();
            return Err(e);
        }
        tell(i);
    }
    wait(enc.flush()).await?;
    chk(&fail)?;
    let _ = enc.close();
    if sound {
        let (l, r): (Float32Array, Float32Array) = (left.unchecked_into(), right.unchecked_into());
        let m = mux.clone();
        let out = Closure::<dyn FnMut(JsValue, JsValue)>::new(move |c: JsValue, meta: JsValue| {
            let c: EncodedAudioChunk = c.unchecked_into();
            let cfg = get(&get(&meta, "decoderConfig"), "description");
            let mut m = m.borrow_mut();
            if cfg.is_object() {
                m.set_audio_description(&bytes(&cfg));
            }
            let a = Uint8Array::new_with_length(c.byte_length());
            let _ = c.copy_to_with_u8_array(&a);
            let du = c.duration().unwrap_or(20_000.);
            m.add_audio(&a.to_vec(), c.timestamp() as i64, du as i64);
        })
        .into_js_value();
        let ae = AudioEncoder::new(&AudioEncoderInit::new(bad().unchecked_ref(), out.unchecked_ref())).map_err(err)?;
        ae.configure(audio_config(&o.audio_codec).unchecked_ref()).map_err(err)?;
        let total = l.length();
        let step = rate / 10;
        let mut at = 0;
        while at < total {
            cancelled()?;
            chk(&fail)?;
            let k = step.min(total - at);
            let b = Float32Array::new_with_length(k * 2);
            b.set(&l.subarray(at, at + k), 0);
            b.set(&r.subarray(at, at + k), k);
            let init = obj(&[
                ("format", "f32-planar".into()),
                ("sampleRate", rate.into()),
                ("numberOfFrames", k.into()),
                ("numberOfChannels", 2.into()),
                ("timestamp", (at as f64 / rate as f64 * 1e6).round().into()),
                ("data", b.into()),
            ]);
            let ad = AudioData::new(init.unchecked_ref()).map_err(err)?;
            ae.encode(&ad).map_err(err)?;
            ad.close();
            at += k;
            while get(&ae, "encodeQueueSize").as_f64().unwrap_or(0.) > 12. {
                sleep(1).await;
            }
        }
        wait(ae.flush()).await?;
        chk(&fail)?;
        let _ = ae.close();
    }
    tell(n);
    let m = std::mem::replace(&mut *mux.borrow_mut(), mp4mux::Muxer::new(None, None));
    finish(m.finish()?, "video/mp4", "mp4")
}

fn bytes(v: &JsValue) -> Vec<u8> {
    // Puede llegar como ArrayBuffer o como vista.
    if v.is_instance_of::<js_sys::ArrayBuffer>() {
        Uint8Array::new(v).to_vec()
    } else {
        let (o, n) = (get(v, "byteOffset").as_f64().unwrap_or(0.), get(v, "byteLength").as_f64().unwrap_or(0.));
        Uint8Array::new_with_byte_offset_and_length(&get(v, "buffer"), o as u32, n as u32).to_vec()
    }
}

pub fn video_config(o: &Opts) -> VideoEncoderConfig {
    let c = VideoEncoderConfig::new(&o.codec, o.h, o.w);
    put(&c, "width", &o.w.into());
    put(&c, "height", &o.h.into());
    put(&c, "bitrate", &o.bitrate.into());
    put(&c, "framerate", &o.fps.into());
    put(&c, "latencyMode", &"quality".into());
    if o.codec.starts_with("avc1") {
        put(&c, "avc", &obj(&[("format", "avc".into())]));
    } else if o.codec.starts_with("hvc1") {
        put(&c, "hevc", &obj(&[("format", "hevc".into())]));
    }
    c
}
pub fn audio_config(codec: &str) -> JsValue {
    obj(&[
        ("codec", codec.into()),
        ("sampleRate", 48_000.into()),
        ("numberOfChannels", 2.into()),
        ("bitrate", if codec == "opus" { 160_000 } else { 192_000 }.into()),
    ])
}
