//! Dispositivo, texturas reutilizables, pipelines y envío de trabajo a la GPU.

use crate::shader;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use vaiven_core::fx::{self, FxDef};

pub const FMT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const FX_STRIDE: u64 = 256;
const LAYER_STRIDE: u64 = 1024;
const SLOTS: usize = 512;

pub struct Tex {
    pub tex: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub w: u32,
    pub h: u32,
}
pub type TexRef = Rc<Tex>;
/// Rectángulo local `[x, y, ancho, alto]`.
pub type Rect = [f64; 4];

#[derive(Default, Clone, Copy, Debug)]
pub struct Stats {
    pub passes: u32,
    pub cache_hits: u32,
    pub bytes: u64,
}

pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub backend: String,
    pub max_tex: u32,
    sampler: wgpu::Sampler,
    fx_bgl: wgpu::BindGroupLayout,
    layer_bgl: wgpu::BindGroupLayout,
    present_bgl: wgpu::BindGroupLayout,
    fx_layout: wgpu::PipelineLayout,
    fx_buf: wgpu::Buffer,
    layer_buf: wgpu::Buffer,
    fx_data: RefCell<Vec<u8>>,
    layer_data: RefCell<Vec<u8>>,
    enc: RefCell<Option<wgpu::CommandEncoder>>,
    pool: RefCell<Vec<(TexRef, u64)>>,
    pipes: RefCell<HashMap<(&'static str, usize), Rc<wgpu::RenderPipeline>>>,
    internal: Vec<FxDef>,
    layer_over: wgpu::RenderPipeline,
    layer_set: wgpu::RenderPipeline,
    present: RefCell<HashMap<wgpu::TextureFormat, Rc<wgpu::RenderPipeline>>>,
    pub empty: TexRef,
    tick: Cell<u64>,
    pub stats: Cell<Stats>,
    /// Restablece el estado de desempaquetado de WebGL antes de copiar imágenes.
    pub fix_unpack: RefCell<Option<Box<dyn Fn()>>>,
}

/// Datos de una pasada de efecto.
pub struct FxPass<'a> {
    pub src: (&'a TexRef, Rect),
    pub orig: (&'a TexRef, Rect),
    pub dst: (&'a TexRef, Rect),
    pub size: [f64; 2],
    pub time: f64,
    pub dur: f64,
    pub seed: f64,
    pub params: [[f32; 4]; fx::PARAM_SLOTS],
}

/// Datos de composición de una capa.
pub struct LayerDraw<'a> {
    pub tex: &'a TexRef,
    pub rect: Rect,
    /// Homografías inversas (composición → local), una por muestra.
    pub inv: &'a [[[f64; 3]; 3]],
    pub opacity: f64,
    pub mode: u32,
    pub clip: Option<&'a TexRef>,
    pub comp: [f64; 2],
    pub density: f64,
}

fn texture_entry(b: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: b,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}
fn sampler_entry(b: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: b,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}
fn uniform_entry(b: u32, size: u64) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: b,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: true,
            min_binding_size: std::num::NonZeroU64::new(size),
        },
        count: None,
    }
}
const FX_SIZE: u64 = 15 * 16;
const LAYER_SIZE: u64 = 51 * 16;

impl Gpu {
    pub fn new(
        instance: wgpu::Instance,
        adapter: wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
    ) -> Gpu {
        let info = adapter.get_info();
        let bgl = |e: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: e })
        };
        let fx_bgl = bgl(&[uniform_entry(0, FX_SIZE), texture_entry(1), texture_entry(2), sampler_entry(3)]);
        let layer_bgl = bgl(&[
            uniform_entry(0, LAYER_SIZE),
            texture_entry(1),
            texture_entry(2),
            texture_entry(3),
            sampler_entry(4),
        ]);
        let present_bgl = bgl(&[texture_entry(0), sampler_entry(1)]);
        let layout = |l: &wgpu::BindGroupLayout| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(l)],
                immediate_size: 0,
            })
        };
        let fx_layout = layout(&fx_bgl);
        let layer_layout = layout(&layer_bgl);
        let sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("capa"),
            source: wgpu::ShaderSource::Wgsl(include_str!("layer.wgsl").into()),
        });
        let over = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let layer_over = pipeline(&device, &layer_layout, &sm, FMT, over);
        let layer_set = pipeline(&device, &layer_layout, &sm, FMT, None);
        let buf = |size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let empty = Rc::new(make_tex(&device, 1, 1));
        let internal = fx::parse(include_str!("internal.wgsl.fx")).expect("programas internos");
        Gpu {
            max_tex: device.limits().max_texture_dimension_2d.min(4096),
            backend: format!("{:?}", info.backend),
            fx_buf: buf(FX_STRIDE * SLOTS as u64),
            layer_buf: buf(LAYER_STRIDE * SLOTS as u64),
            instance,
            adapter,
            device,
            queue,
            sampler,
            fx_bgl,
            layer_bgl,
            present_bgl,
            fx_layout,
            fx_data: Default::default(),
            layer_data: Default::default(),
            enc: Default::default(),
            pool: Default::default(),
            pipes: Default::default(),
            internal,
            layer_over,
            layer_set,
            present: Default::default(),
            empty,
            tick: Cell::new(0),
            stats: Default::default(),
            fix_unpack: RefCell::new(None),
        }
    }

    /// Textura de trabajo: reutiliza la primera libre del mismo tamaño.
    pub fn acquire(&self, w: u32, h: u32) -> TexRef {
        let (w, h) = (w.clamp(1, self.max_tex), h.clamp(1, self.max_tex));
        let mut p = self.pool.borrow_mut();
        let now = self.tick.get();
        if let Some(e) = p.iter_mut().find(|e| e.0.w == w && e.0.h == h && Rc::strong_count(&e.0) == 1) {
            e.1 = now;
            return e.0.clone();
        }
        let t = Rc::new(make_tex(&self.device, w, h));
        p.push((t.clone(), now));
        t
    }
    /// Avanza el reloj de la piscina y libera lo que lleva tiempo sin usarse.
    pub fn end_frame(&self) {
        self.flush();
        let now = self.tick.get() + 1;
        self.tick.set(now);
        let mut p = self.pool.borrow_mut();
        p.retain(|e| {
            let keep = Rc::strong_count(&e.0) > 1 || now - e.1 < 12;
            if !keep {
                e.0.tex.destroy();
            }
            keep
        });
        let bytes = p.iter().map(|e| e.0.w as u64 * e.0.h as u64 * 4).sum();
        let mut s = self.stats.get();
        s.bytes = bytes;
        self.stats.set(s);
    }
    pub fn before_copy(&self) {
        if let Some(f) = self.fix_unpack.borrow().as_ref() {
            f()
        }
    }
    pub fn hit(&self) {
        let mut s = self.stats.get();
        s.cache_hits += 1;
        self.stats.set(s);
    }

    pub fn flush(&self) {
        let Some(enc) = self.enc.borrow_mut().take() else { return };
        let mut f = self.fx_data.borrow_mut();
        let mut l = self.layer_data.borrow_mut();
        if !f.is_empty() {
            self.queue.write_buffer(&self.fx_buf, 0, &f);
        }
        if !l.is_empty() {
            self.queue.write_buffer(&self.layer_buf, 0, &l);
        }
        self.queue.submit([enc.finish()]);
        f.clear();
        l.clear();
    }

    fn push(&self, layer: bool, data: &[f32]) -> u32 {
        let (cell, stride) =
            if layer { (&self.layer_data, LAYER_STRIDE) } else { (&self.fx_data, FX_STRIDE) };
        if cell.borrow().len() >= stride as usize * SLOTS {
            self.flush();
        }
        let mut v = cell.borrow_mut();
        let o = v.len();
        v.extend_from_slice(bytemuck::cast_slice(data));
        v.resize(o + stride as usize, 0);
        o as u32
    }

    fn pass(
        &self,
        dst: &Tex,
        load: wgpu::LoadOp<wgpu::Color>,
        f: impl FnOnce(&mut wgpu::RenderPass),
    ) {
        let mut e = self.enc.borrow_mut();
        let e = e.get_or_insert_with(|| self.device.create_command_encoder(&Default::default()));
        let mut p = e.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &dst.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        f(&mut p);
        let mut s = self.stats.get();
        s.passes += 1;
        self.stats.set(s);
    }

    pub fn clear(&self, t: &TexRef, c: [f64; 4]) {
        let col = wgpu::Color { r: c[0] * c[3], g: c[1] * c[3], b: c[2] * c[3], a: c[3] };
        self.pass(t, wgpu::LoadOp::Clear(col), |_| {});
    }

    fn def(&self, id: &str) -> Option<&FxDef> {
        self.internal.iter().find(|d| d.id == id)
    }
    fn fx_pipe(&self, d: &FxDef, pass: usize) -> Rc<wgpu::RenderPipeline> {
        let k = (d.id, pass);
        if let Some(p) = self.pipes.borrow().get(&k) {
            return p.clone();
        }
        let sm = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(d.id),
            source: wgpu::ShaderSource::Wgsl(shader::effect_source(d, pass).into()),
        });
        let p = Rc::new(pipeline(&self.device, &self.fx_layout, &sm, FMT, None));
        self.pipes.borrow_mut().insert(k, p.clone());
        p
    }

    pub fn run_internal(&self, id: &str, p: &FxPass) {
        if let Some(d) = self.def(id) {
            self.run(d, 0, p);
        }
    }

    pub fn run(&self, d: &FxDef, pass: usize, p: &FxPass) {
        let pipe = self.fx_pipe(d, pass);
        let density = p.dst.0.w as f64 / p.dst.1[2].max(1e-6);
        let mut u = [0f32; 60];
        let r = |u: &mut [f32], i: usize, r: Rect| {
            for k in 0..4 {
                u[i + k] = r[k] as f32;
            }
        };
        r(&mut u, 0, p.src.1);
        r(&mut u, 4, p.orig.1);
        r(&mut u, 8, p.dst.1);
        r(&mut u, 12, [p.size[0].max(1e-3), p.size[1].max(1e-3), p.time, density]);
        r(&mut u, 16, [p.dur, p.seed, (p.time / p.dur.max(1e-6)).clamp(0., 1.), 0.]);
        u[20..60].copy_from_slice(bytemuck::cast_slice(&p.params));
        let off = self.push(false, &u);
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.fx_bgl,
            entries: &[
                buf_entry(&self.fx_buf, FX_SIZE),
                tex_bind(1, &p.src.0.view),
                tex_bind(2, &p.orig.0.view),
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        self.pass(p.dst.0, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), |rp| {
            rp.set_pipeline(&pipe);
            rp.set_bind_group(0, &bg, &[off]);
            rp.draw(0..3, 0..1);
        });
    }

    /// Dibuja la capa sobre `dst`. Con `back`, mezcla leyendo el fondo;
    /// sin él, usa la mezcla por hardware dentro de `scissor`.
    pub fn draw_layer(&self, d: &LayerDraw, dst: &TexRef, back: Option<&TexRef>, scissor: [u32; 4]) {
        let mut u = [0f32; 204];
        let n = d.inv.len().clamp(1, 16);
        for (k, m) in d.inv.iter().take(16).enumerate() {
            for (r, row) in m.iter().enumerate() {
                for (c, v) in row.iter().enumerate() {
                    u[(k * 3 + r) * 4 + c] = *v as f32;
                }
            }
        }
        for k in 0..4 {
            u[192 + k] = d.rect[k] as f32;
        }
        u[196..204].copy_from_slice(&[
            d.opacity as f32,
            n as f32,
            d.mode as f32,
            d.clip.is_some() as u32 as f32,
            d.comp[0] as f32,
            d.comp[1] as f32,
            d.density as f32,
            back.is_none() as u32 as f32,
        ]);
        let off = self.push(true, &u);
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layer_bgl,
            entries: &[
                buf_entry(&self.layer_buf, LAYER_SIZE),
                tex_bind(1, &d.tex.view),
                tex_bind(2, &back.unwrap_or(&self.empty).view),
                tex_bind(3, &d.clip.unwrap_or(&self.empty).view),
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        let load = if back.is_some() {
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
        } else {
            wgpu::LoadOp::Load
        };
        self.pass(dst, load, |rp| {
            rp.set_pipeline(if back.is_some() { &self.layer_set } else { &self.layer_over });
            rp.set_bind_group(0, &bg, &[off]);
            if back.is_none() {
                rp.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
            }
            rp.draw(0..3, 0..1);
        });
    }

    /// Copia una textura final a una superficie visible.
    pub fn present(&self, t: &TexRef, view: &wgpu::TextureView, format: wgpu::TextureFormat) {
        let pipe = self
            .present
            .borrow_mut()
            .entry(format)
            .or_insert_with(|| {
                let l = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: None,
                    bind_group_layouts: &[Some(&self.present_bgl)],
                    immediate_size: 0,
                });
                let sm = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("presentar"),
                    source: wgpu::ShaderSource::Wgsl(include_str!("present.wgsl").into()),
                });
                Rc::new(pipeline(&self.device, &l, &sm, format, None))
            })
            .clone();
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.present_bgl,
            entries: &[
                tex_bind(0, &t.view),
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        self.flush();
        let mut e = self.device.create_command_encoder(&Default::default());
        {
            let mut p = e.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            p.set_pipeline(&pipe);
            p.set_bind_group(0, &bg, &[]);
            p.draw(0..3, 0..1);
        }
        self.queue.submit([e.finish()]);
    }

    /// Inicia la lectura de una textura; `done` recibe RGBA premultiplicado.
    pub fn read(&self, t: &TexRef, done: impl FnOnce(Option<Vec<u8>>) + wgpu::WasmNotSend + 'static) {
        self.flush();
        let stride = (t.w * 4).div_ceil(256) * 256;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: stride as u64 * t.h as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut e = self.device.create_command_encoder(&Default::default());
        e.copy_texture_to_buffer(
            t.tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            t.tex.size(),
        );
        self.queue.submit([e.finish()]);
        let (w, h) = (t.w as usize * 4, t.h as usize);
        let b = buf.clone();
        buf.map_async(wgpu::MapMode::Read, .., move |r| {
            if r.is_err() {
                return done(None);
            }
            let mut out = Vec::with_capacity(w * h);
            if let Ok(m) = b.get_mapped_range(..) {
                for y in 0..h {
                    let o = y * stride as usize;
                    out.extend_from_slice(&m[o..o + w]);
                }
            }
            b.unmap();
            done((out.len() == w * h).then_some(out));
        });
    }
}

fn buf_entry(b: &wgpu::Buffer, size: u64) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding: 0,
        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
            buffer: b,
            offset: 0,
            size: std::num::NonZeroU64::new(size),
        }),
    }
}
fn tex_bind(i: u32, v: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding: i, resource: wgpu::BindingResource::TextureView(v) }
}

pub fn make_tex(d: &wgpu::Device, w: u32, h: u32) -> Tex {
    let tex = d.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FMT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    Tex { view: tex.create_view(&Default::default()), tex, w, h }
}

fn pipeline(
    d: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    sm: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: sm,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: sm,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    })
}
