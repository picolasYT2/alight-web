//! Composición de módulos WGSL a partir del registro de efectos.

use vaiven_core::fx::FxDef;

pub const PRELUDE: &str = include_str!("prelude.wgsl");

/// Fuente WGSL completa de una pasada de un efecto.
pub fn effect_source(d: &FxDef, pass: usize) -> String {
    let (decl, set) = d.wgsl_params();
    format!(
        "{PRELUDE}\n{decl}\n{}\n{}\n@fragment\nfn fs(i: VOut) -> @location(0) vec4f {{\n  setup();\n{set}  return clamp(fx(U.dst.xy + i.uv * U.dst.zw), vec4f(0.0), vec4f(1.0));\n}}\n",
        d.common, d.passes[pass].code
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Valida cada efecto con naga y comprueba que se traduce a GLSL ES 3.00 (WebGL2).
    #[test]
    fn efectos_validos_en_wgsl_y_webgl2() {
        let mut bad = vec![];
        for d in vaiven_core::fx::all() {
            for i in 0..d.passes.len() {
                let src = effect_source(d, i);
                if let Err(e) = check(&src) {
                    bad.push(format!("== {} (pasada {i})\n{e}", d.id));
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
    pub fn check(src: &str) -> Result<(), String> {
        use naga::{back::glsl, front::wgsl, valid};
        let m = wgsl::parse_str(src).map_err(|e| e.emit_to_string(src))?;
        let info = valid::Validator::new(valid::ValidationFlags::all(), valid::Capabilities::empty())
            .validate(&m)
            .map_err(|e| e.emit_to_string(src))?;
        let opt = glsl::Options {
            version: glsl::Version::Embedded { version: 300, is_webgl: true },
            ..Default::default()
        };
        let pipe = glsl::PipelineOptions {
            shader_stage: naga::ShaderStage::Fragment,
            entry_point: "fs".into(),
            multiview: None,
        };
        let mut out = String::new();
        glsl::Writer::new(&mut out, &m, &info, &opt, &pipe, Default::default())
            .and_then(|mut w| w.write())
            .map_err(|e| format!("GLSL: {e}"))?;
        Ok(())
    }
}
