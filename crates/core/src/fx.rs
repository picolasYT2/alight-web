//! Registro de efectos. Cada efecto es un bloque de un archivo `.fx`:
//! metadatos en español (parámetros, rangos, margen) y pasadas WGSL.
//! La interfaz y el motor gráfico se generan a partir de estos datos.

use crate::anim::Prop;
use crate::model::{Effect, Id};
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PKind {
    Float,
    Angle,
    Bool,
    Enum,
    Color,
    /// Punto en píxeles locales de la capa.
    Point,
}

#[derive(Debug)]
pub struct ParamDef {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: PKind,
    pub def: [f64; 4],
    pub min: f64,
    pub max: f64,
    pub options: Vec<&'static str>,
    /// Posición en el uniforme: (vector, componente).
    pub slot: (usize, usize),
}

#[derive(Debug)]
pub struct Pass {
    /// Factor de resolución de la salida.
    pub scale: f64,
    /// Si se indica, la resolución baja según este radio para acotar el muestreo.
    pub auto: Option<&'static str>,
    pub code: &'static str,
}

#[derive(Debug)]
pub struct FxDef {
    pub id: &'static str,
    pub name: &'static str,
    pub cat: &'static str,
    pub params: Vec<ParamDef>,
    /// Margen extra: suma de `coef·|param|` más constante.
    pub pad: Vec<(Option<&'static str>, f64)>,
    pub passes: Vec<Pass>,
    /// Funciones auxiliares compartidas por las pasadas.
    pub common: &'static str,
    /// Depende del tiempo aunque no tenga claves.
    pub timed: bool,
    /// Efecto de transformación: se aplica a la matriz, no a píxeles.
    pub motion: bool,
}

pub const PARAM_SLOTS: usize = 10;

pub static CATS: &[(&str, &str)] = &[
    ("blur", "Desenfoque"),
    ("color", "Color y luz"),
    ("key", "Croma y mate"),
    ("distort", "Distorsión"),
    ("stylize", "Estilizar"),
    ("repeat", "Repetir"),
    ("motion", "Movimiento"),
    ("gen", "Generar"),
    ("edge", "Borde y sombra"),
    ("wipe", "Transición"),
    ("three", "3D"),
];

static SOURCES: &[&str] = &[
    include_str!("../effects/blur.fx"),
    include_str!("../effects/color.fx"),
    include_str!("../effects/key.fx"),
    include_str!("../effects/distort.fx"),
    include_str!("../effects/stylize.fx"),
    include_str!("../effects/repeat.fx"),
    include_str!("../effects/motion.fx"),
    include_str!("../effects/gen.fx"),
    include_str!("../effects/edge.fx"),
    include_str!("../effects/wipe.fx"),
    include_str!("../effects/three.fx"),
];

pub fn all() -> &'static [FxDef] {
    static R: OnceLock<Vec<FxDef>> = OnceLock::new();
    R.get_or_init(|| SOURCES.iter().flat_map(|s| parse(s).expect("registro de efectos")).collect())
}
pub fn get(id: &str) -> Option<&'static FxDef> {
    all().iter().find(|e| e.id == id)
}
pub fn create(id: Id, kind: &str) -> Option<Effect> {
    let d = get(kind)?;
    let params = d.params.iter().map(|p| (p.id.to_string(), p.prop())).collect();
    Some(Effect { id, kind: kind.into(), on: true, params, raw: None })
}

impl ParamDef {
    pub fn dim(&self) -> usize {
        match self.kind {
            PKind::Color => 4,
            PKind::Point => 2,
            _ => 1,
        }
    }
    pub fn prop(&self) -> Prop {
        Prop::new(&self.def[..self.dim()])
    }
}

impl FxDef {
    /// Empaqueta los parámetros evaluados en el uniforme.
    pub fn pack(&self, params: &BTreeMap<String, Prop>, t: f64) -> [[f32; 4]; PARAM_SLOTS] {
        let mut u = [[0f32; 4]; PARAM_SLOTS];
        for p in &self.params {
            let v = params.get(p.id).map_or(p.def, |q| q.at(t));
            for c in 0..p.dim() {
                u[p.slot.0][p.slot.1 + c] = v[c] as f32;
            }
        }
        u
    }
    pub fn padding(&self, params: &BTreeMap<String, Prop>, t: f64, size: f64) -> f64 {
        self.pad
            .iter()
            .map(|(p, k)| match p {
                None => *k,
                // Término relativo al lado mayor de la capa.
                Some("size") => size * k,
                Some(id) => {
                    let v = params.get(*id).map_or([0.; 4], |q| q.at(t));
                    v[0].abs().max(v[1].abs()) * k
                }
            })
            .sum::<f64>()
            .clamp(0., 2000.)
    }
    /// Declara cada parámetro como variable global con su nombre.
    pub fn wgsl_params(&self) -> (String, String) {
        let (mut d, mut s) = (String::new(), String::new());
        for p in &self.params {
            let (i, c) = p.slot;
            let (ty, sw) = match p.kind {
                PKind::Color => ("vec4f", ""),
                PKind::Point => ("vec2f", if c == 0 { ".xy" } else { ".zw" }),
                _ => ("f32", [".x", ".y", ".z", ".w"][c]),
            };
            d += &format!("var<private> {}: {ty};\n", p.id);
            s += &format!("  {} = U.p[{i}]{sw};\n", p.id);
        }
        (d, s)
    }
}

pub fn parse(src: &'static str) -> Result<Vec<FxDef>, String> {
    let mut out: Vec<FxDef> = vec![];
    // Sección de código abierta: índice de inicio dentro de `src`.
    enum Sec {
        None,
        Common(usize),
        Pass(usize, &'static str),
    }
    let mut sec = Sec::None;
    let mut pos = 0;
    let close = |sec: &mut Sec, end: usize, out: &mut Vec<FxDef>| {
        match std::mem::replace(sec, Sec::None) {
            Sec::Common(s) => out.last_mut().unwrap().common = &src[s..end],
            Sec::Pass(s, k) => out.last_mut().unwrap().passes.push(Pass {
                scale: k.parse().unwrap_or(1.),
                auto: k.strip_prefix("auto:"),
                code: &src[s..end],
            }),
            Sec::None => {}
        };
    };
    for line in src.split_inclusive('\n') {
        let start = pos;
        pos += line.len();
        let l = line.trim_end();
        let kw = l.split_whitespace().next().unwrap_or("");
        if !matches!(kw, "@effect" | "@param" | "@pad" | "@timed" | "@motion" | "@common" | "@pass" | "@end") {
            continue;
        }
        close(&mut sec, start, &mut out);
        let err = || format!("línea inválida: {l}");
        let rest = l[kw.len()..].trim();
        match kw {
            "@effect" => {
                let mut q = rest.splitn(3, '"');
                let id = q.next().ok_or_else(err)?.trim();
                let name = q.next().ok_or_else(err)?;
                let cat = q.next().ok_or_else(err)?.trim();
                if !CATS.iter().any(|c| c.0 == cat) {
                    return Err(err());
                }
                out.push(FxDef { id, name, cat, params: vec![], pad: vec![], passes: vec![], common: "", timed: false, motion: false });
            }
            "@param" => {
                let e = out.last_mut().ok_or_else(err)?;
                let mut q = rest.splitn(3, '"');
                let mut h = q.next().ok_or_else(err)?.split_whitespace();
                let (id, ty) = (h.next().ok_or_else(err)?, h.next().ok_or_else(err)?);
                let name = q.next().ok_or_else(err)?;
                let a: Vec<&'static str> = q.next().unwrap_or("").split_whitespace().collect();
                let n = |i: usize, d: f64| a.get(i).and_then(|v| v.parse().ok()).unwrap_or(d);
                let (mut def, mut min, mut max, mut options) = ([0.; 4], 0., 1., vec![]);
                let kind = match ty {
                    "float" => {
                        (def[0], min, max) = (n(0, 0.), n(1, 0.), n(2, 100.));
                        PKind::Float
                    }
                    "angle" => {
                        (def[0], min, max) = (n(0, 0.), -3600., 3600.);
                        PKind::Angle
                    }
                    "bool" => {
                        def[0] = n(0, 0.);
                        PKind::Bool
                    }
                    "enum" => {
                        def[0] = n(0, 0.);
                        options = a[1..].join(" ").leak().split('|').collect();
                        PKind::Enum
                    }
                    "color" => {
                        def = crate::math::parse_color(a.first().ok_or_else(err)?).ok_or_else(err)?;
                        PKind::Color
                    }
                    "point" => {
                        (def[0], def[1], min, max) = (n(0, 0.), n(1, 0.), -2000., 2000.);
                        PKind::Point
                    }
                    _ => return Err(err()),
                };
                e.params.push(ParamDef { id, name, kind, def, min, max, options, slot: (0, 0) });
            }
            "@pad" => {
                let e = out.last_mut().ok_or_else(err)?;
                for term in rest.split('+').map(str::trim) {
                    let (a, b) = term.split_once('*').unwrap_or((term, "1"));
                    let k = b.trim().parse().map_err(|_| err())?;
                    e.pad.push(match a.trim().parse::<f64>() {
                        Ok(c) => (None, c * k),
                        Err(_) => (Some(a.trim()), k),
                    });
                }
            }
            "@timed" => out.last_mut().ok_or_else(err)?.timed = true,
            "@motion" => out.last_mut().ok_or_else(err)?.motion = true,
            "@common" => sec = Sec::Common(pos),
            "@pass" => sec = Sec::Pass(pos, rest),
            _ => {}
        }
    }
    close(&mut sec, src.len(), &mut out);
    for e in &mut out {
        // Empaquetado: colores, puntos y por último escalares.
        let (mut i, mut c) = (0, 0);
        for want in [4, 2, 1] {
            for p in e.params.iter_mut().filter(|p| p.dim() == want) {
                if c + want > 4 {
                    (i, c) = (i + 1, 0);
                }
                p.slot = (i, c);
                c += want;
                if c == 4 {
                    (i, c) = (i + 1, 0);
                }
            }
        }
        if i * 4 + c > PARAM_SLOTS * 4 {
            return Err(format!("{}: demasiados parámetros", e.id));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registro_valido() {
        let a = all();
        for (i, e) in a.iter().enumerate() {
            assert!(!a[..i].iter().any(|o| o.id == e.id), "duplicado {}", e.id);
            assert!(e.motion || !e.passes.is_empty(), "{} sin pasadas", e.id);
            for (p, _) in &e.pad {
                assert!(p.is_none_or(|p| p == "size" || e.params.iter().any(|q| q.id == p)), "{}: margen", e.id);
            }
            for p in e.passes.iter().filter_map(|p| p.auto) {
                assert!(e.params.iter().any(|q| q.id == p), "{}: auto", e.id);
            }
            for p in &e.params {
                assert!(p.max > p.min && p.def[0] >= p.min.min(0.), "{}.{}", e.id, p.id);
            }
        }
    }
}
