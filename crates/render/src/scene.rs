//! Recorre el documento y emite pasadas. Mantiene una caché por capa:
//! si nada de lo que afecta a sus píxeles cambió, solo se recompone.

use crate::gpu::*;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use vaiven_core::fx;
use vaiven_core::math::inv3;
use vaiven_core::*;

/// Qué debe dibujar el rasterizador vectorial.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Raster {
    /// Relleno y bordes.
    Full,
    /// Solo la silueta del relleno en blanco.
    Mask,
    /// Solo los bordes.
    Strokes,
}

pub struct MediaTex {
    pub tex: TexRef,
    /// Tamaño natural ya rotado.
    pub w: f64,
    pub h: f64,
    pub rotation: f64,
    /// Cambia cuando cambia el contenido (p. ej. otro fotograma de video).
    pub version: u64,
}

/// Recursos que aporta la plataforma (navegador).
pub trait Source {
    fn media(&mut self, gpu: &Gpu, l: &Layer, id: Id, media_ms: f64) -> Option<MediaTex>;
    /// Rasteriza figuras, trazados y texto a `density` px por unidad.
    fn raster(&mut self, gpu: &Gpu, l: &Layer, t: f64, density: f64, what: Raster) -> Option<(TexRef, Rect)>;
    /// Tamaño del contenido sin bordes `[ancho, alto]`.
    fn measure(&mut self, l: &Layer, t: f64) -> [f64; 2];
}

struct Cached {
    key: u64,
    tex: TexRef,
    rect: Rect,
    used: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Quality {
    /// Píxeles de salida por unidad de composición.
    pub density: f64,
    pub blur_samples: usize,
}

pub struct Renderer {
    pub gpu: Gpu,
    cache: HashMap<(Id, u8), Cached>,
    frame: u64,
}

struct Ctx<'a> {
    p: &'a Project,
    q: Quality,
}

fn h64(f: impl FnOnce(&mut std::collections::hash_map::DefaultHasher)) -> u64 {
    let mut h = Default::default();
    f(&mut h);
    h.finish()
}
fn hf(h: &mut impl Hasher, v: f64) {
    // Redondeo: evita invalidar por ruido numérico.
    ((v * 4096.).round() as i64).hash(h);
}

/// Huella de todo lo que afecta a los píxeles propios de la capa.
fn content_hash(l: &Layer, t: f64, media_ms: f64) -> u64 {
    h64(|h| {
        l.each_prop(&mut |k, p| {
            if !k.starts_with("tf.") && !k.starts_with("clip.") && !k.starts_with("fx.") {
                let v = p.at(t);
                for x in &v[..p.n as usize] {
                    hf(h, *x);
                }
            }
        });
        (l.fill.kind as u8, l.fill.media, l.fill.fit as u8).hash(h);
        l.fill.stops.iter().for_each(|s| hf(h, s.at));
        for s in &l.strokes {
            (s.on, s.cap as u8, s.align as u8).hash(h);
        }
        match &l.kind {
            Kind::Shape(s) => s.kind.hash(h),
            Kind::Path { contours, even_odd } => {
                even_odd.hash(h);
                for c in contours {
                    c.closed.hash(h);
                    for n in &c.nodes {
                        for v in n.p.iter().chain(&n.i).chain(&n.o) {
                            hf(h, *v);
                        }
                    }
                }
            }
            Kind::Text(x) => {
                (&x.text, &x.font, x.weight, x.italic, x.align as u8).hash(h);
                (x.anim.on, x.anim.unit as u8, x.anim.order as u8).hash(h);
            }
            _ => {}
        }
        if l.media().is_some() {
            hf(h, media_ms);
        }
    })
}
fn effects_hash(l: &Layer, t: f64) -> u64 {
    h64(|h| {
        for e in l.effects.iter().filter(|e| e.on) {
            let Some(d) = fx::get(&e.kind) else { continue };
            if d.motion {
                continue;
            }
            e.kind.hash(h);
            for (k, p) in &e.params {
                k.hash(h);
                p.at(t).iter().for_each(|v| hf(h, *v));
            }
            if d.timed {
                hf(h, t);
            }
        }
    })
}

impl Renderer {
    pub fn new(gpu: Gpu) -> Self {
        Renderer { gpu, cache: HashMap::new(), frame: 0 }
    }
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    /// Renderiza una composición completa en `t`. `bg` nulo = transparente.
    pub fn render(
        &mut self,
        p: &Project,
        scene: &Scene,
        t: f64,
        bg: Option<[f64; 4]>,
        q: Quality,
        src: &mut dyn Source,
    ) -> TexRef {
        self.frame += 1;
        self.gpu.stats.set(Stats { bytes: self.gpu.stats.get().bytes, ..Default::default() });
        let out = self.comp(&Ctx { p, q }, scene, t, bg, q.density, src);
        self.gpu.end_frame();
        let now = self.frame;
        self.cache.retain(|_, c| now - c.used < 90);
        out
    }

    fn comp(&mut self, c: &Ctx, s: &Scene, t: f64, bg: Option<[f64; 4]>, density: f64, src: &mut dyn Source) -> TexRef {
        let lim = self.gpu.max_tex as f64;
        let density = density.min(lim / s.w).min(lim / s.h);
        let (w, h) = ((s.w * density).round().max(1.) as u32, (s.h * density).round().max(1.) as u32);
        let mut acc = self.gpu.acquire(w, h);
        self.gpu.clear(&acc, bg.unwrap_or([0.; 4]));
        let view = s.view(t);
        let vis: Vec<&Layer> = s
            .layers
            .iter()
            .rev()
            .filter(|l| !l.hidden && l.visual() && l.active(t))
            .collect();
        let mut base: Option<TexRef> = None;
        for (i, l) in vis.iter().enumerate() {
            let needs_base = !l.clip_below && vis.get(i + 1).is_some_and(|n| n.clip_below);
            if !l.clip_below {
                base = None;
            }
            let lt = t - l.start;
            let mo = motion::eval(l, lt);
            let opacity = (l.tf.opacity.f(lt) * mo.alpha).clamp(0., 1.);
            if opacity <= 0.001 {
                if needs_base {
                    let b = self.gpu.acquire(w, h);
                    self.gpu.clear(&b, [0.; 4]);
                    base = Some(b);
                }
                continue;
            }
            let m = view.mul(&s.world(l, t));
            let Some((tex, rect)) = self.layer(c, s, l, t, &m, density, &acc, src) else { continue };
            // Muestras temporales para el desenfoque de movimiento.
            let mut inv = vec![];
            if l.shutter > 0. {
                let span = c.p.frame() * l.shutter / 360.;
                let ends: Vec<_> = [-0.5, 0.5]
                    .iter()
                    .map(|k| {
                        let u = t + span * k;
                        s.view(u).mul(&s.world(l, u))
                    })
                    .collect();
                let moved = corners(rect)
                    .iter()
                    .map(|q| match (ends[0].project(q[0], q[1]), ends[1].project(q[0], q[1])) {
                        (Some(a), Some(b)) => (a[0] - b[0]).hypot(a[1] - b[1]) * density,
                        _ => 1e3,
                    })
                    .fold(0., f64::max);
                let n = if moved < 0.75 { 1 } else { (moved / 1.5).ceil().clamp(4., c.q.blur_samples as f64) as usize };
                if n > 1 {
                    for k in 0..n {
                        let u = t + span * ((k as f64 + 0.5) / n as f64 - 0.5);
                        inv.extend(inv3(s.view(u).mul(&s.world(l, u)).plane()));
                    }
                }
            }
            if inv.is_empty() {
                inv.extend(inv3(m.plane()));
            }
            if inv.is_empty() {
                continue;
            }
            let sc = if inv.len() > 1 { [0, 0, w, h] } else { scissor(&m, rect, density, w, h) };
            let clip = if l.clip_below { base.clone() } else { None };
            let draw = LayerDraw {
                tex: &tex,
                rect,
                inv: &inv,
                opacity,
                mode: l.blend.index(),
                clip: clip.as_ref(),
                comp: [s.w, s.h],
                density,
            };
            if needs_base {
                let b = self.gpu.acquire(w, h);
                self.gpu.clear(&b, [0.; 4]);
                self.gpu.draw_layer(&LayerDraw { mode: 0, clip: None, ..draw }, &b, None, [0, 0, w, h]);
                base = Some(b);
            }
            if l.blend == Blend::Normal {
                if sc[2] > 0 && sc[3] > 0 {
                    self.gpu.draw_layer(&draw, &acc, None, sc);
                }
            } else {
                let next = self.gpu.acquire(w, h);
                self.gpu.draw_layer(&draw, &next, Some(&acc), [0, 0, w, h]);
                acc = next;
            }
        }
        acc
    }

    /// Píxeles de la capa (contenido + efectos) en su espacio local.
    #[allow(clippy::too_many_arguments)]
    fn layer(
        &mut self,
        c: &Ctx,
        s: &Scene,
        l: &Layer,
        t: f64,
        m: &Mat4,
        comp_density: f64,
        back: &TexRef,
        src: &mut dyn Source,
    ) -> Option<(TexRef, Rect)> {
        let lt = t - l.start;
        let size = match &l.kind {
            Kind::Group(g) => [g.w, g.h],
            _ => src.measure(l, lt),
        };
        if size[0] < 0.01 && size[1] < 0.01 {
            return None;
        }
        // Densidad según el tamaño en pantalla, en escalones para no
        // invalidar la caché con cada variación de escala.
        let k = pixel_scale(m, size) * comp_density;
        let cap = self.gpu.max_tex as f64 * 0.75 / size[0].max(size[1]).max(1.);
        let step = |v: f64| 2f64.powf((v.max(0.02).log2() * 4.).ceil() / 4.);
        let density = step(k).min(4.).min(cap);
        let media_ms = l.media().map_or(0., |id| l.clip.media_time(lt, l.dur(), c.p.media_dur(Some(id))));
        let backdrop = l.fill.kind == FillKind::Backdrop;
        let base_key = match &l.kind {
            Kind::Group(g) => self.group_hash(c, g, lt, src),
            _ => content_hash(l, lt, media_ms),
        };
        // Un video puede entregar otro fotograma para el mismo instante.
        let media = match l.media() {
            Some(id) => Some(src.media(&self.gpu, l, id, media_ms)?),
            None => None,
        };
        let key = h64(|h| {
            base_key.hash(h);
            hf(h, density);
            media.as_ref().map(|m| m.version).hash(h);
        });
        let (mut tex, mut rect) = match self.cached((l.id, 0), key, !backdrop) {
            Some(r) => r,
            None => {
                let r = self.content(c, s, l, t, m, density, size, media.as_ref(), back, src)?;
                self.store((l.id, 0), key, &r, backdrop);
                r
            }
        };
        let dof = s.dof(l, t);
        let active: Vec<(&Effect, &fx::FxDef)> = l
            .effects
            .iter()
            .filter(|e| e.on)
            .filter_map(|e| Some((e, fx::get(&e.kind)?)))
            .filter(|(_, d)| !d.motion)
            .collect();
        if active.is_empty() && dof < 0.5 {
            return Some((tex, rect));
        }
        let ekey = h64(|h| {
            (key, effects_hash(l, lt)).hash(h);
            hf(h, dof);
        });
        if let Some(r) = self.cached((l.id, 1), ekey, !backdrop) {
            return Some(r);
        }
        for (e, d) in active {
            (tex, rect) = self.effect(d, &e.params, lt, l, size, density, tex, rect);
        }
        if dof >= 0.5 {
            if let Some(d) = fx::get("blur_gauss") {
                let r = dof / (k / comp_density).max(1e-3);
                let p = [("radius".to_string(), Prop::one(r))].into();
                (tex, rect) = self.effect(d, &p, lt, l, size, density, tex, rect);
            }
        }
        let r = (tex, rect);
        self.store((l.id, 1), ekey, &r, backdrop);
        Some(r)
    }

    #[allow(clippy::too_many_arguments)]
    fn effect(
        &mut self,
        d: &fx::FxDef,
        params: &std::collections::BTreeMap<String, Prop>,
        lt: f64,
        l: &Layer,
        size: [f64; 2],
        density: f64,
        tex: TexRef,
        rect: Rect,
    ) -> (TexRef, Rect) {
        let g = &self.gpu;
        let pad = d.padding(params, lt, size[0].max(size[1])).ceil();
        let dst_rect = [rect[0] - pad, rect[1] - pad, rect[2] + pad * 2., rect[3] + pad * 2.];
        let lim = g.max_tex as f64;
        let den = density.min(lim / dst_rect[2]).min(lim / dst_rect[3]);
        let packed = d.pack(params, lt);
        let (mut cur, mut cur_rect) = (tex.clone(), rect);
        for (i, ps) in d.passes.iter().enumerate() {
            let auto = ps.auto.map_or(1., |r| {
                let r = params.get(r).map_or(0., |p| p.f(lt)).abs() * den;
                (20. / r.max(20.)).max(0.06)
            });
            let q = den * ps.scale * auto;
            let out = g.acquire((dst_rect[2] * q).ceil() as u32, (dst_rect[3] * q).ceil() as u32);
            g.run(
                d,
                i,
                &FxPass {
                    src: (&cur, cur_rect),
                    orig: (&tex, rect),
                    dst: (&out, dst_rect),
                    size,
                    time: lt / 1000.,
                    dur: l.dur() / 1000.,
                    seed: (l.id % 997) as f64,
                    params: packed,
                },
            );
            cur = out;
            cur_rect = dst_rect;
        }
        (cur, cur_rect)
    }

    #[allow(clippy::too_many_arguments)]
    fn content(
        &mut self,
        c: &Ctx,
        s: &Scene,
        l: &Layer,
        t: f64,
        m: &Mat4,
        density: f64,
        size: [f64; 2],
        media: Option<&MediaTex>,
        back: &TexRef,
        src: &mut dyn Source,
    ) -> Option<(TexRef, Rect)> {
        let lt = t - l.start;
        let rect = [-size[0] / 2., -size[1] / 2., size[0], size[1]];
        if let Kind::Group(g) = &l.kind {
            let inner = Scene { layers: &g.layers, w: g.w, h: g.h };
            return Some((self.comp(c, &inner, lt, None, density, src), rect));
        }
        let backdrop = l.fill.kind == FillKind::Backdrop;
        if media.is_none() && !backdrop {
            return src.raster(&self.gpu, l, lt, density, Raster::Full);
        }
        // Un rectángulo simple no necesita silueta: el borde ya se suaviza al componer.
        let plain = matches!(&l.kind, Kind::Shape(s) if s.kind == "rect" && s.params.get("r").is_none_or(|p| p.f(lt) < 0.01));
        let (mask, rect) = if plain {
            (None, rect)
        } else {
            let (t, r) = src.raster(&self.gpu, l, lt, density, Raster::Mask)?;
            (Some(t), r)
        };
        let out = self
            .gpu
            .acquire((rect[2] * density).ceil() as u32, (rect[3] * density).ceil() as u32);
        let mut params = [[0f32; 4]; fx::PARAM_SLOTS];
        let (id, tex) = if let Some(md) = media {
            let f = l.fill.frame.at(lt);
            let (kx, ky) = (size[0] / md.w.max(1.), size[1] / md.h.max(1.));
            let (fw, fh) = match l.fill.fit {
                Fit::Cover => (md.w * kx.max(ky), md.h * kx.max(ky)),
                Fit::Contain => (md.w * kx.min(ky), md.h * kx.min(ky)),
                Fit::Stretch => (size[0], size[1]),
            };
            let ratio = md.w / (fw * f[2].abs().max(0.01) * density);
            let n = (ratio / 1.4).ceil().clamp(1., 4.);
            params[0] = f.map(|v| v as f32);
            params[1] = [fw as f32, fh as f32, mask.is_some() as u32 as f32, n as f32];
            params[2][0] = md.rotation as f32;
            ("_media", &md.tex)
        } else {
            // Local → UV del fondo ya compuesto.
            let uv = Mat4::scale(1. / s.w, 1. / s.h, 1.).mul(m).plane();
            for (r, row) in uv.iter().enumerate() {
                for (k, v) in row.iter().enumerate() {
                    params[r][k] = *v as f32;
                }
            }
            params[3][0] = mask.is_some() as u32 as f32;
            ("_backdrop", back)
        };
        let base = FxPass {
            src: (tex, rect),
            orig: (mask.as_ref().unwrap_or(&self.gpu.empty), rect),
            dst: (&out, rect),
            size,
            time: 0.,
            dur: 1.,
            seed: 0.,
            params,
        };
        self.gpu.run_internal(id, &base);
        if l.strokes.iter().any(|s| s.on) {
            if let Some((st, sr)) = src.raster(&self.gpu, l, lt, density, Raster::Strokes) {
                let fin = self
                    .gpu
                    .acquire((sr[2] * density).ceil() as u32, (sr[3] * density).ceil() as u32);
                self.gpu.run_internal(
                    "_over",
                    &FxPass { src: (&out, rect), orig: (&st, sr), dst: (&fin, sr), ..base },
                );
                return Some((fin, sr));
            }
        }
        Some((out, rect))
    }

    /// Huella recursiva de un grupo: permite reutilizarlo mientras sea estático.
    #[allow(clippy::only_used_in_recursion)]
    fn group_hash(&self, c: &Ctx, g: &Group, t: f64, src: &mut dyn Source) -> u64 {
        h64(|h| {
            hf(h, g.w);
            hf(h, g.h);
            let s = Scene { layers: &g.layers, w: g.w, h: g.h };
            s.view(t).0.iter().for_each(|v| hf(h, *v));
            for l in &g.layers {
                if l.hidden || !l.active(t) || !l.visual() {
                    continue;
                }
                let lt = t - l.start;
                s.world(l, t).0.iter().for_each(|v| hf(h, *v));
                if l.shutter > 0. {
                    // El arrastre depende de la velocidad: compara un instante vecino.
                    s.world(l, t + 4.).0.iter().for_each(|v| hf(h, *v));
                }
                hf(h, l.tf.opacity.f(lt) * motion::eval(l, lt).alpha);
                hf(h, s.dof(l, t));
                hf(h, l.shutter);
                (l.id, l.blend as u8, l.clip_below).hash(h);
                effects_hash(l, lt).hash(h);
                match &l.kind {
                    Kind::Group(g) => self.group_hash(c, g, lt, src).hash(h),
                    _ => {
                        let md = c.p.media_dur(l.media());
                        let mt = l.clip.media_time(lt, l.dur(), md);
                        content_hash(l, lt, mt).hash(h);
                        if let Some(id) = l.media() {
                            src.media(&self.gpu, l, id, mt).map(|m| m.version).hash(h);
                        }
                    }
                }
            }
        })
    }

    fn cached(&mut self, id: (Id, u8), key: u64, allow: bool) -> Option<(TexRef, Rect)> {
        let c = self.cache.get_mut(&id).filter(|c| allow && c.key == key)?;
        c.used = self.frame;
        self.gpu.hit();
        Some((c.tex.clone(), c.rect))
    }
    fn store(&mut self, id: (Id, u8), key: u64, r: &(TexRef, Rect), skip: bool) {
        if skip {
            self.cache.remove(&id);
        } else {
            self.cache.insert(id, Cached { key, tex: r.0.clone(), rect: r.1, used: self.frame });
        }
    }
}

pub fn corners(r: Rect) -> [[f64; 2]; 4] {
    [[r[0], r[1]], [r[0] + r[2], r[1]], [r[0] + r[2], r[1] + r[3]], [r[0], r[1] + r[3]]]
}

/// Escala máxima en pantalla (px de composición por unidad local).
fn pixel_scale(m: &Mat4, size: [f64; 2]) -> f64 {
    let (x, y) = (size[0] / 2., size[1] / 2.);
    let mut k: f64 = 0.;
    for c in [[0., 0.], [-x, -y], [x, -y], [x, y], [-x, y]] {
        if let Some(p) = m.project(c[0], c[1]) {
            for d in [[1., 0.], [0., 1.]] {
                if let Some(q) = m.project(c[0] + d[0], c[1] + d[1]) {
                    k = k.max((p[0] - q[0]).hypot(p[1] - q[1]));
                }
            }
        }
    }
    k.max(1e-3)
}

fn scissor(m: &Mat4, r: Rect, d: f64, w: u32, h: u32) -> [u32; 4] {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for c in corners(r) {
        let Some(p) = m.project(c[0], c[1]) else { return [0, 0, w, h] };
        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
    }
    let x0 = (b[0] * d - 2.).floor().clamp(0., w as f64) as u32;
    let y0 = (b[1] * d - 2.).floor().clamp(0., h as f64) as u32;
    let x1 = (b[2] * d + 2.).ceil().clamp(0., w as f64) as u32;
    let y1 = (b[3] * d + 2.).ceil().clamp(0., h as f64) as u32;
    [x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0)]
}
