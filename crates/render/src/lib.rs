//! Motor gráfico de Vaivén sobre wgpu (WebGPU con alternativa WebGL2).
pub mod gpu;
pub mod scene;
pub mod shader;
pub use gpu::{Gpu, Tex, TexRef};
pub use scene::{MediaTex, Quality, Raster, Renderer, Source};
pub use wgpu;
