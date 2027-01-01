//! Rasterizado de figuras, trazados y texto con Canvas 2D (acelerado por GPU
//! en los navegadores) y subida directa a textura, sin pasar por la CPU.

use std::collections::HashMap;
use std::rc::Rc;
use vaiven_core::math::hash01;
use vaiven_core::path::{Path, Seg};
use vaiven_core::*;
use vaiven_render::gpu::{Gpu, Rect, TexRef};
use vaiven_render::{wgpu, Raster};
use crate::dom::obj;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{CanvasGradient, CanvasWindingRule, OffscreenCanvas, OffscreenCanvasRenderingContext2d as Ctx, Path2d};

#[derive(Clone, Debug)]
pub struct Glyph {
    pub s: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub line: usize,
    pub word: usize,
}
#[derive(Debug)]
pub struct Layout {
    pub glyphs: Vec<Glyph>,
    /// Líneas completas: texto, x, y.
    pub lines: Vec<(String, f64, f64)>,
    pub w: f64,
    pub h: f64,
    pub words: usize,
}

pub struct Rasterizer {
    canvas: OffscreenCanvas,
    ctx: Ctx,
    layouts: HashMap<u64, Rc<Layout>>,
}

pub fn path2d(p: &Path) -> Path2d {
    let o = Path2d::new().expect("Path2D");
    for s in &p.0 {
        match s {
            Seg::M(a) => o.move_to(a[0], a[1]),
            Seg::L(a) => o.line_to(a[0], a[1]),
            Seg::C(a, b, c) => o.bezier_curve_to(a[0], a[1], b[0], b[1], c[0], c[1]),
            Seg::Z => o.close_path(),
        }
    }
    o
}
pub fn css(c: &[f64; 4]) -> String {
    let b = |v: f64| (v.clamp(0., 1.) * 255.).round();
    format!("rgba({},{},{},{})", b(c[0]), b(c[1]), b(c[2]), c[3].clamp(0., 1.))
}

/// Divide en grupos visibles: une marcas combinantes, variantes y secuencias ZWJ.
fn clusters(s: &str) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    let mut join = false;
    for c in s.chars() {
        let u = c as u32;
        let ext = matches!(u, 0x300..=0x36F | 0x200D | 0xFE00..=0xFE0F | 0x1F3FB..=0x1F3FF | 0x20D0..=0x20FF | 0xE0020..=0xE007F);
        let flag = (0x1F1E6..=0x1F1FF).contains(&u)
            && v.last().is_some_and(|l| {
                l.chars().count() == 1 && l.chars().all(|c| (0x1F1E6..=0x1F1FF).contains(&(c as u32)))
            });
        match v.last_mut() {
            Some(l) if ext || join || flag => l.push(c),
            _ => v.push(c.to_string()),
        }
        join = u == 0x200D;
    }
    v
}

fn font(t: &Text, size: f64) -> String {
    format!(
        "{}{} {size}px \"{}\", Inter, system-ui, sans-serif",
        if t.italic { "italic " } else { "" },
        t.weight,
        t.font.replace('"', "")
    )
}

enum Paint {
    Color(String),
    Grad(CanvasGradient),
}

impl Rasterizer {
    pub fn new() -> Result<Self, String> {
        let canvas = OffscreenCanvas::new(4, 4).map_err(crate::dom::err)?;
        let ctx = canvas
            .get_context("2d")
            .map_err(crate::dom::err)?
            .ok_or("Canvas 2D no disponible")?
            .unchecked_into();
        Ok(Rasterizer { canvas, ctx, layouts: HashMap::new() })
    }
    pub fn clear(&mut self) {
        self.layouts.clear();
    }

    pub fn layout(&mut self, t: &Text, at: f64) -> Rc<Layout> {
        use std::hash::{Hash, Hasher};
        let (size, sp, lead, wrap) =
            (t.size.f(at).clamp(1., 4000.), t.spacing.f(at), t.leading.f(at), t.wrap.f(at));
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&t.text, &t.font, t.weight, t.italic, t.align as u8).hash(&mut h);
        for v in [size, sp, lead, wrap] {
            v.to_bits().hash(&mut h);
        }
        let key = h.finish();
        if let Some(l) = self.layouts.get(&key) {
            return l.clone();
        }
        if self.layouts.len() > 256 {
            self.layouts.clear();
        }
        // Mide a tamaño fijo: los anchos escalan de forma lineal.
        let k = size / 100.;
        self.ctx.set_font(&font(t, 100.));
        let ms = |s: &str| self.ctx.measure_text(s).map_or(0., |m| m.width()) * k;
        let gap = sp * size / 1000.;
        let width = |s: &str| ms(s) + gap * clusters(s).len() as f64;
        let mut lines: Vec<String> = vec![];
        for para in t.text.split('\n') {
            if wrap <= 0. {
                lines.push(para.into());
                continue;
            }
            let mut cur = String::new();
            for w in para.split_inclusive(' ') {
                if !cur.is_empty() && width((cur.clone() + w).trim_end()) > wrap {
                    lines.push(cur.trim_end().to_string());
                    cur.clear();
                }
                // Palabras más anchas que la caja: corta por caracteres.
                if width(w.trim_end()) > wrap {
                    for c in clusters(w) {
                        if !cur.is_empty() && width(&(cur.clone() + &c)) > wrap {
                            lines.push(std::mem::take(&mut cur));
                        }
                        cur += &c;
                    }
                } else {
                    cur += w;
                }
            }
            lines.push(cur.trim_end().to_string());
        }
        let lh = size * lead / 100.;
        let ws: Vec<f64> = lines.iter().map(|l| (width(l) - gap).max(0.)).collect();
        let w = ws.iter().copied().fold(wrap.max(0.), f64::max).max(size * 0.2);
        let h = lh * (lines.len() - 1) as f64 + size * 1.2;
        let mut o = Layout { glyphs: vec![], lines: vec![], w, h, words: 0 };
        let mut word = 0;
        for (i, l) in lines.iter().enumerate() {
            let x0 = match t.align {
                Align::Left => -w / 2.,
                Align::Center => -ws[i] / 2.,
                Align::Right => w / 2. - ws[i],
            };
            let y = -h / 2. + size * 0.95 + lh * i as f64;
            let mut pre = String::new();
            let mut space = true;
            for (n, c) in clusters(l).into_iter().enumerate() {
                // El ancho del prefijo conserva el interletraje de la fuente.
                let x = x0 + ms(&pre) + gap * n as f64;
                let blank = c.trim().is_empty();
                if !blank && space {
                    word += 1;
                }
                space = blank;
                if !blank {
                    o.glyphs.push(Glyph { w: ms(&c), x, y, line: i, word: word - 1, s: c.clone() });
                }
                pre += &c;
            }
            o.lines.push((l.clone(), x0, y));
        }
        o.words = word;
        let o = Rc::new(o);
        self.layouts.insert(key, o.clone());
        o
    }

    /// Tamaño del contenido sin bordes.
    pub fn measure(&mut self, l: &Layer, t: f64) -> [f64; 2] {
        match &l.kind {
            Kind::Shape(s) => {
                let v = s.size.at(t);
                if shapes::def(&s.kind).is_some_and(|d| d.open) {
                    let w = l.strokes.iter().filter(|s| s.on).map(|s| s.width.f(t)).fold(1., f64::max);
                    return [v[0].max(w), v[1].max(w)];
                }
                [v[0].max(0.), v[1].max(0.)]
            }
            Kind::Path { .. } => {
                let b = l.path(t).and_then(|p| p.bounds()).unwrap_or([-50., -50., 50., 50.]);
                [2. * b[0].abs().max(b[2].abs()).max(1.), 2. * b[1].abs().max(b[3].abs()).max(1.)]
            }
            Kind::Text(x) => {
                let o = self.layout(x, t);
                let c = x.curve.f(t).to_radians();
                if c.abs() > 0.01 {
                    let r = o.w / c.abs();
                    let half = (c.abs() / 2.).min(std::f64::consts::PI);
                    let w = if half > 1.57 { 2. * r } else { 2. * r * half.sin() };
                    return [w + o.h * 2., (r * (1. - half.cos()) + o.h) * 2.];
                }
                [o.w, o.h]
            }
            Kind::Group(g) => [g.w, g.h],
            _ => [100., 100.],
        }
    }

    fn paint(&self, f: &Fill, t: f64, size: [f64; 2], mask: bool) -> Option<Paint> {
        if mask {
            return Some(Paint::Color("#fff".into()));
        }
        let p = |q: &Prop| {
            let v = q.at(t);
            [v[0] * size[0], v[1] * size[1]]
        };
        let (a, b) = (p(&f.g0), p(&f.g1));
        let r = (a[0] - b[0]).hypot(a[1] - b[1]).max(0.01);
        let g = match f.kind {
            FillKind::None => return None,
            FillKind::Linear => self.ctx.create_linear_gradient(a[0], a[1], b[0], b[1]),
            FillKind::Radial => self.ctx.create_radial_gradient(a[0], a[1], 0., a[0], a[1], r).ok()?,
            FillKind::Sweep => self.conic((b[1] - a[1]).atan2(b[0] - a[0]), a)?,
            _ => return Some(Paint::Color(css(&f.color.at(t)))),
        };
        for s in &f.stops {
            let _ = g.add_color_stop(s.at.clamp(0., 1.) as f32, &css(&s.color.at(t)));
        }
        Some(Paint::Grad(g))
    }
    /// `createConicGradient` aún no está en los enlaces generados.
    fn conic(&self, ang: f64, c: [f64; 2]) -> Option<CanvasGradient> {
        let f: js_sys::Function = crate::dom::get(&self.ctx, "createConicGradient").dyn_into().ok()?;
        f.call3(&self.ctx, &ang.into(), &c[0].into(), &c[1].into()).ok()?.dyn_into().ok()
    }
    fn use_fill(&self, p: &Paint) {
        match p {
            Paint::Color(c) => self.ctx.set_fill_style_str(c),
            Paint::Grad(g) => self.ctx.set_fill_style_canvas_gradient(g),
        }
    }
    fn use_stroke(&self, s: &Stroke, t: f64, k: f64) {
        let c = &self.ctx;
        c.set_stroke_style_str(&css(&s.color.at(t)));
        c.set_line_width((s.width.f(t) * k).max(0.));
        c.set_line_cap(match s.cap {
            Cap::Round => "round",
            Cap::Butt => "butt",
            Cap::Square => "square",
        });
        c.set_line_join("round");
        let d = s.dash.at(t);
        let arr = js_sys::Array::new();
        if d[0] > 0. {
            arr.push(&d[0].into());
            arr.push(&if d[1] > 0. { d[1] } else { d[0] }.into());
        }
        let _ = c.set_line_dash(&arr);
        c.set_line_dash_offset(-d[2]);
    }

    pub fn draw(&mut self, gpu: &Gpu, l: &Layer, t: f64, density: f64, what: Raster) -> Option<(TexRef, Rect)> {
        let size = self.measure(l, t);
        let stroke = l
            .strokes
            .iter()
            .filter(|s| s.on)
            .map(|s| s.width.f(t) * if s.align == StrokeAlign::Outside { 1. } else { 0.5 })
            .fold(0., f64::max);
        let mut pad = if what == Raster::Mask { 1. } else { stroke + 2. };
        let layout = match &l.kind {
            Kind::Text(x) => {
                let o = self.layout(x, t);
                // Margen para rasgos que salen de la caja y para el animador.
                pad += x.size.f(t) * 0.35;
                if x.anim.on {
                    let v = x.anim.offset.at(t);
                    pad += v[0].abs().max(v[1].abs()) + o.h.min(x.size.f(t) * 2.) * (x.anim.scale.f(t) / 100.).max(1.) * 0.6;
                }
                Some(o)
            }
            _ => None,
        };
        let rect = [-size[0] / 2. - pad, -size[1] / 2. - pad, size[0] + 2. * pad, size[1] + 2. * pad];
        let lim = gpu.max_tex as f64;
        let d = density.min(lim / rect[2]).min(lim / rect[3]);
        let (w, h) = ((rect[2] * d).ceil().max(1.) as u32, (rect[3] * d).ceil().max(1.) as u32);
        self.canvas.set_width(w);
        self.canvas.set_height(h);
        let c = self.ctx.clone();
        let _ = c.set_transform(w as f64 / rect[2], 0., 0., h as f64 / rect[3], -rect[0] * w as f64 / rect[2], -rect[1] * h as f64 / rect[3]);
        let mask = what == Raster::Mask;
        if let (Kind::Text(x), Some(o)) = (&l.kind, layout) {
            self.text(l, x, &o, t, size, what);
        } else {
            let full = l.path(t)?;
            let tr = l.trim.at(t);
            let trimmed = tr[1] - tr[0] < 99.999;
            let open = match &l.kind {
                Kind::Shape(s) => shapes::def(&s.kind).is_some_and(|d| d.open),
                Kind::Path { contours, .. } => contours.iter().all(|c| !c.closed),
                _ => false,
            };
            let rule = match &l.kind {
                Kind::Path { even_odd: true, .. } => CanvasWindingRule::Evenodd,
                _ => CanvasWindingRule::Nonzero,
            };
            let fp = path2d(&full);
            if what != Raster::Strokes && !open {
                if let Some(p) = self.paint(&l.fill, t, size, mask) {
                    self.use_fill(&p);
                    c.fill_with_path_2d_and_winding(&fp, rule);
                }
            }
            if !mask {
                let sp = if trimmed { path2d(&full.trim(tr[0] / 100., tr[1] / 100., tr[2] / 100.)) } else { fp.clone() };
                for s in l.strokes.iter().filter(|s| s.on && s.width.f(t) > 0.) {
                    c.save();
                    let align = if open { StrokeAlign::Center } else { s.align };
                    match align {
                        StrokeAlign::Center => self.use_stroke(s, t, 1.),
                        StrokeAlign::Inside => {
                            c.clip_with_path_2d_and_winding(&fp, rule);
                            self.use_stroke(s, t, 2.);
                        }
                        StrokeAlign::Outside => {
                            let inv = Path2d::new().ok()?;
                            inv.rect(rect[0], rect[1], rect[2], rect[3]);
                            inv.add_path(&fp);
                            c.clip_with_path_2d_and_winding(&inv, CanvasWindingRule::Evenodd);
                            self.use_stroke(s, t, 2.);
                        }
                    }
                    c.stroke_with_path(&sp);
                    c.restore();
                }
            }
        }
        let tex = upload(gpu, wgpu::ExternalImageSource::OffscreenCanvas(self.canvas.clone()), w, h, None);
        Some((tex, rect))
    }

    fn text(&self, l: &Layer, x: &Text, o: &Layout, t: f64, size: [f64; 2], what: Raster) {
        let c = &self.ctx;
        c.set_font(&font(x, x.size.f(t).clamp(1., 4000.)));
        let fill = if what == Raster::Strokes { None } else { self.paint(&l.fill, t, size, what == Raster::Mask) };
        let put = |s: &str, px: f64, py: f64| {
            // Bordes exteriores detrás del relleno; los demás, encima.
            let under = |s: &&Stroke| s.align != StrokeAlign::Inside;
            let ss = || l.strokes.iter().filter(|s| s.on && what != Raster::Mask && s.width.f(t) > 0.);
            for k in ss().filter(under) {
                self.use_stroke(k, t, if k.align == StrokeAlign::Outside { 2. } else { 1. });
                let _ = c.stroke_text(s, px, py);
            }
            if let Some(p) = &fill {
                self.use_fill(p);
                let _ = c.fill_text(s, px, py);
            }
            for k in ss().filter(|s| !under(s)) {
                self.use_stroke(k, t, 1.);
                let _ = c.stroke_text(s, px, py);
            }
        };
        let curve = x.curve.f(t).to_radians();
        let a = &x.anim;
        if !a.on && curve.abs() < 0.01 {
            if x.spacing.f(t).abs() < 1e-6 {
                for (s, px, py) in &o.lines {
                    put(s, *px, *py);
                }
            } else {
                for g in &o.glyphs {
                    put(&g.s, g.x, g.y);
                }
            }
            return;
        }
        let n = match a.unit {
            Unit::Char => o.glyphs.len(),
            Unit::Word => o.words,
            Unit::Line => o.lines.len(),
        }
        .max(1);
        let unit = |i: usize, g: &Glyph| match a.unit {
            Unit::Char => i,
            Unit::Word => g.word,
            Unit::Line => g.line,
        };
        // Centro de cada unidad, para girar y escalar sobre sí misma.
        let mut boxes = vec![[f64::MAX, f64::MIN, 0.]; n];
        for (i, g) in o.glyphs.iter().enumerate() {
            let b = &mut boxes[unit(i, g).min(n - 1)];
            b[0] = b[0].min(g.x);
            b[1] = b[1].max(g.x + g.w);
            b[2] = g.y - x.size.f(t) * 0.35;
        }
        let rank: Vec<f64> = match a.order {
            Order::Random => {
                let mut v: Vec<usize> = (0..n).collect();
                v.sort_by(|p, q| hash01(*p as u64 * 31 + l.id).total_cmp(&hash01(*q as u64 * 31 + l.id)));
                let mut r = vec![0.; n];
                v.iter().enumerate().for_each(|(k, u)| r[*u] = k as f64);
                r
            }
            _ => (0..n)
                .map(|i| match a.order {
                    Order::Backward => (n - 1 - i) as f64,
                    Order::Center => ((i as f64) - (n as f64 - 1.) / 2.).abs() * 2.,
                    _ => i as f64,
                })
                .collect(),
        };
        let span = (a.overlap.f(t) / 100.).clamp(1. / n as f64, 1.);
        let prog = (a.progress.f(t) / 100.).clamp(0., 1.);
        let (off, rot, sc, al) = (a.offset.at(t), a.rot.f(t), a.scale.f(t) / 100., a.alpha.f(t) / 100.);
        for (i, g) in o.glyphs.iter().enumerate() {
            let u = unit(i, g).min(n - 1);
            let mut k = 0.;
            if a.on {
                let st = if n > 1 { rank[u] / (n - 1) as f64 * (1. - span) } else { 0. };
                let q = ((prog - st) / span).clamp(0., 1.);
                k = (1. - q).powi(3);
            }
            let alpha = 1. + (al - 1.) * k.min(1.);
            if alpha <= 0.002 {
                continue;
            }
            c.save();
            c.set_global_alpha(alpha.clamp(0., 1.));
            if curve.abs() > 0.01 {
                // Coloca sobre un arco cuyo largo es el ancho del texto.
                let r = o.w / curve;
                let gx = g.x + g.w / 2.;
                let _ = c.translate(0., r - (r.abs() * (1. - (curve / 2.).cos()) * curve.signum()) / 2.);
                let _ = c.rotate(gx / r);
                let _ = c.translate(-gx, -r);
            }
            if k > 0. {
                let b = boxes[u];
                let (cx, cy) = ((b[0] + b[1]) / 2., b[2]);
                let _ = c.translate(cx + off[0] * k, cy + off[1] * k);
                let _ = c.rotate((rot * k).to_radians());
                let z = 1. + (sc - 1.) * k;
                let _ = c.scale(z, z);
                let _ = c.translate(-cx, -cy);
            }
            put(&g.s, g.x, g.y);
            c.restore();
        }
    }
}

thread_local!(static COPY_OK: std::cell::Cell<bool> = const { std::cell::Cell::new(true) });

/// Copia un recurso del navegador a una textura con alfa premultiplicado.
/// Nunca entra en pánico: si el navegador rechaza la copia directa, pasa
/// por un mapa de bits y, como último recurso, por la CPU.
pub fn upload(gpu: &Gpu, src: wgpu::ExternalImageSource, w: u32, h: u32, reuse: Option<TexRef>) -> TexRef {
    // Lo ya registrado debe ejecutarse antes: la textura puede ser reciclada.
    gpu.flush();
    let t = reuse.filter(|t| t.w == w && t.h == h).unwrap_or_else(|| gpu.acquire(w, h));
    let raw: JsValue = match &src {
        wgpu::ExternalImageSource::ImageBitmap(v) => v.into(),
        wgpu::ExternalImageSource::HTMLImageElement(v) => v.into(),
        wgpu::ExternalImageSource::HTMLVideoElement(v) => v.into(),
        wgpu::ExternalImageSource::ImageData(v) => v.into(),
        wgpu::ExternalImageSource::HTMLCanvasElement(v) => v.into(),
        wgpu::ExternalImageSource::OffscreenCanvas(v) => v.into(),
        wgpu::ExternalImageSource::VideoFrame(v) => v.into(),
    };
    if let (Some(q), Some(x)) = (gpu.queue.as_webgpu(), t.tex.as_webgpu()) {
        let (q, x): (JsValue, JsValue) = (q.clone().into(), x.clone().into());
        if COPY_OK.with(|c| c.get()) && copy(&q, &raw, &x, t.w, t.h) {
            return t;
        }
        // Algunas GPU no aceptan lienzos 2D como origen; los mapas de bits, sí.
        if let Some(c) = raw.dyn_ref::<OffscreenCanvas>() {
            if let Ok(b) = c.transfer_to_image_bitmap() {
                let ok = copy(&q, &b, &x, t.w, t.h);
                if ok {
                    COPY_OK.with(|c| c.set(false));
                }
                if !ok {
                    by_cpu(gpu, &b, &t);
                }
                b.close();
                return t;
            }
        }
        if !copy(&q, &raw, &x, t.w, t.h) {
            by_cpu(gpu, &raw, &t);
        }
        return t;
    }
    // WebGL ignora el alfa premultiplicado en los mapas de bits: se dibujan
    // antes en un lienzo, donde sí se respeta.
    let src = match src {
        wgpu::ExternalImageSource::ImageBitmap(_) | wgpu::ExternalImageSource::VideoFrame(_) => {
            let Ok(c) = OffscreenCanvas::new(t.w, t.h) else { return t };
            if let Ok(Some(x)) = c.get_context("2d") {
                crate::media::call_draw(&x, &raw, t.w as f64, t.h as f64);
            }
            wgpu::ExternalImageSource::OffscreenCanvas(c)
        }
        s => s,
    };
    // WebGL: wgpu aplaza la copia hasta el siguiente envío, cuando el lienzo
    // ya podría haber cambiado; los envíos vacíos la fuerzan aquí.
    gpu.queue.submit([]);
    gpu.before_copy();
    gpu.queue.copy_external_image_to_texture(
        &wgpu::CopyExternalImageSourceInfo { source: src, origin: wgpu::Origin2d::ZERO, flip_y: false },
        wgpu::CopyExternalImageDestInfo {
            texture: &t.tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
            color_space: wgpu::PredefinedColorSpace::Srgb,
            premultiplied_alpha: true,
        },
        wgpu::Extent3d { width: t.w, height: t.h, depth_or_array_layers: 1 },
    );
    gpu.queue.submit([]);
    t
}

fn copy(q: &JsValue, src: &JsValue, tex: &JsValue, w: u32, h: u32) -> bool {
    let Ok(f) = crate::dom::get(q, "copyExternalImageToTexture").dyn_into::<js_sys::Function>() else { return false };
    let s = obj(&[("source", src.clone())]);
    let d = obj(&[("texture", tex.clone()), ("premultipliedAlpha", true.into())]);
    let z = js_sys::Array::of2(&w.into(), &h.into());
    f.call3(q, &s, &d, &z).is_ok()
}
/// Lectura en memoria: lenta, pero funciona en cualquier navegador.
fn by_cpu(gpu: &Gpu, src: &JsValue, t: &TexRef) {
    let Ok(c) = OffscreenCanvas::new(t.w, t.h) else { return };
    let Ok(Some(x)) = c.get_context_with_context_options("2d", &obj(&[("willReadFrequently", true.into())])) else { return };
    crate::media::call_draw(&x, src, t.w as f64, t.h as f64);
    let Ok(d) = x.unchecked_into::<Ctx>().get_image_data(0, 0, t.w as i32, t.h as i32) else { return };
    let mut px = d.data().0;
    for p in px.chunks_exact_mut(4) {
        let a = p[3] as u32;
        for v in &mut p[..3] {
            *v = ((*v as u32 * a + 127) / 255) as u8;
        }
    }
    gpu.queue.write_texture(
        t.tex.as_image_copy(),
        &px,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(t.w * 4), rows_per_image: None },
        t.tex.size(),
    );
}
