//! Inicialización del motor gráfico sobre un lienzo visible o fuera de pantalla.

use crate::dom::get;
use vaiven_render::{wgpu, Gpu, Renderer, TexRef};
use wasm_bindgen::JsCast;
use web_sys::{HtmlCanvasElement, OffscreenCanvas};

pub enum Target {
    Canvas(HtmlCanvasElement),
    Offscreen(OffscreenCanvas),
}

pub struct Gfx {
    pub r: Renderer,
    surface: wgpu::Surface<'static>,
    cfg: wgpu::SurfaceConfiguration,
    target: Target,
}

/// Indica si el navegador ofrece un adaptador WebGPU real.
async fn has_webgpu() -> bool {
    let gpu = get(&get(&js_sys::global(), "navigator"), "gpu");
    let Ok(f) = get(&gpu, "requestAdapter").dyn_into::<js_sys::Function>() else { return false };
    let Ok(p) = f.call0(&gpu).map(|p| p.unchecked_into::<js_sys::Promise>()) else { return false };
    matches!(crate::dom::wait(p).await, Ok(a) if !a.is_null() && !a.is_undefined())
}

impl Gfx {
    /// `force_gl` obliga a usar WebGL2 (útil para pruebas y compatibilidad).
    pub async fn new(target: Target, force_gl: bool) -> Result<Gfx, String> {
        // Un lienzo no puede cambiar de tipo de contexto: se decide antes de tocarlo.
        let web = !force_gl && has_webgpu().await;
        let mut d = wgpu::InstanceDescriptor::new_without_display_handle();
        d.backends = if web { wgpu::Backends::BROWSER_WEBGPU } else { wgpu::Backends::GL };
        let inst = wgpu::Instance::new(d);
        let st = match &target {
            Target::Canvas(c) => wgpu::SurfaceTarget::Canvas(c.clone()),
            Target::Offscreen(c) => wgpu::SurfaceTarget::OffscreenCanvas(c.clone()),
        };
        let surface = inst.create_surface(st).map_err(|e| format!("Superficie gráfica: {e}"))?;
        let ad = inst
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|e| format!("No hay aceleración gráfica (WebGPU o WebGL2): {e}"))?;
        let al = ad.limits();
        let mut lim = if web { wgpu::Limits::default() } else { wgpu::Limits::downlevel_webgl2_defaults() };
        lim.max_texture_dimension_2d = al.max_texture_dimension_2d.min(8192);
        let (dev, q) = ad
            .request_device(&wgpu::DeviceDescriptor {
                required_limits: lim,
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                ..Default::default()
            })
            .await
            .map_err(|e| format!("Dispositivo gráfico: {e}"))?;
        let caps = surface.get_capabilities(&ad);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
            .or(caps.formats.first().copied())
            .ok_or("Formato de superficie no disponible")?;
        let pre = wgpu::CompositeAlphaMode::PreMultiplied;
        let cfg = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: 2,
            height: 2,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: if caps.alpha_modes.contains(&pre) { pre } else { wgpu::CompositeAlphaMode::Auto },
            view_formats: vec![],
        };
        let gpu = Gpu::new(inst, ad, dev, q);
        if !web {
            // El mismo contexto que usa wgpu: solo se corrige el estado de desempaquetado.
            let ctx = match &target {
                Target::Canvas(c) => c.get_context("webgl2"),
                Target::Offscreen(c) => c.get_context("webgl2"),
            };
            if let Ok(Some(c)) = ctx {
                if let Ok(f) = get(&c, "pixelStorei").dyn_into::<js_sys::Function>() {
                    *gpu.fix_unpack.borrow_mut() = Some(Box::new(move || {
                        // UNPACK_ROW_LENGTH, _SKIP_ROWS, _SKIP_PIXELS, _SKIP_IMAGES, _IMAGE_HEIGHT
                        for k in [0x0CF2, 0x0CF3, 0x0CF4, 0x806D, 0x806E] {
                            let _ = f.call2(&c, &k.into(), &0.into());
                        }
                    }));
                }
            }
        }
        Ok(Gfx { r: Renderer::new(gpu), surface, cfg, target })
    }
    pub fn backend(&self) -> &'static str {
        if self.r.gpu.backend.contains("WebGpu") {
            "WebGPU"
        } else {
            "WebGL2"
        }
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        let lim = self.r.gpu.max_tex;
        let (w, h) = (w.clamp(1, lim), h.clamp(1, lim));
        if (w, h) == (self.cfg.width, self.cfg.height) {
            return;
        }
        match &self.target {
            Target::Canvas(c) => {
                c.set_width(w);
                c.set_height(h);
            }
            Target::Offscreen(c) => {
                c.set_width(w);
                c.set_height(h);
            }
        }
        self.cfg.width = w;
        self.cfg.height = h;
        self.surface.configure(&self.r.gpu.device, &self.cfg);
    }
    pub fn show(&mut self, t: &TexRef) -> bool {
        use wgpu::CurrentSurfaceTexture as S;
        let f = match self.surface.get_current_texture() {
            S::Success(f) | S::Suboptimal(f) => f,
            _ => {
                self.surface.configure(&self.r.gpu.device, &self.cfg);
                return false;
            }
        };
        let v = f.texture.create_view(&Default::default());
        self.r.gpu.present(t, &v, self.cfg.format);
        self.r.gpu.queue.present(f);
        true
    }
    /// Lee una textura como RGBA sin premultiplicar.
    pub async fn read(&self, t: &TexRef) -> Result<Vec<u8>, String> {
        let cell = std::rc::Rc::new(std::cell::RefCell::new(None));
        let c = cell.clone();
        self.r.gpu.read(t, move |d| *c.borrow_mut() = Some(d));
        for i in 0..4000 {
            let _ = self.r.gpu.device.poll(wgpu::PollType::Poll);
            if let Some(d) = cell.borrow_mut().take() {
                let mut d = d.ok_or("No se pudo leer la imagen de la GPU")?;
                for p in d.chunks_exact_mut(4) {
                    let a = p[3] as u32;
                    if a > 0 && a < 255 {
                        for v in &mut p[..3] {
                            *v = ((*v as u32 * 255 + a / 2) / a).min(255) as u8;
                        }
                    }
                }
                return Ok(d);
            }
            crate::dom::sleep(if i < 20 { 0 } else { 4 }).await;
        }
        Err("La GPU no respondió".into())
    }
}
