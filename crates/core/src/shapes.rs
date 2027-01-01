//! Catálogo de figuras paramétricas. Cada parámetro es animable.

use crate::path::{Path, Seg, P};

pub struct ShapeParam {
    pub id: &'static str,
    pub name: &'static str,
    pub def: f64,
    pub min: f64,
    pub max: f64,
}
pub struct ShapeDef {
    pub id: &'static str,
    pub name: &'static str,
    /// Parámetros además de ancho y alto.
    pub params: &'static [ShapeParam],
    /// Las figuras abiertas (líneas) usan borde en lugar de relleno.
    pub open: bool,
}

const fn sp(id: &'static str, name: &'static str, def: f64, min: f64, max: f64) -> ShapeParam {
    ShapeParam { id, name, def, min, max }
}
const ROUND: ShapeParam = sp("r", "Redondeo", 0., 0., 500.);

pub static SHAPES: &[ShapeDef] = &[
    ShapeDef { id: "rect", name: "Rectángulo", params: &[ROUND], open: false },
    ShapeDef { id: "ellipse", name: "Elipse", params: &[], open: false },
    ShapeDef { id: "poly", name: "Polígono", params: &[sp("n", "Lados", 6., 3., 24.), ROUND], open: false },
    ShapeDef {
        id: "star",
        name: "Estrella",
        params: &[sp("n", "Puntas", 5., 3., 32.), sp("in", "Radio interior %", 45., 1., 100.), ROUND],
        open: false,
    },
    ShapeDef { id: "tri", name: "Triángulo", params: &[sp("sk", "Vértice %", 50., 0., 100.), ROUND], open: false },
    ShapeDef { id: "para", name: "Paralelogramo", params: &[sp("sk", "Inclinación %", 25., 0., 100.), ROUND], open: false },
    ShapeDef { id: "trap", name: "Trapecio", params: &[sp("top", "Lado superior %", 60., 0., 100.), ROUND], open: false },
    ShapeDef { id: "pie", name: "Sector", params: &[sp("a0", "Inicio", 0., -360., 360.), sp("sw", "Apertura", 270., 0., 360.)], open: false },
    ShapeDef {
        id: "ring",
        name: "Anillo",
        params: &[sp("in", "Hueco %", 60., 0., 99.), sp("a0", "Inicio", 0., -360., 360.), sp("sw", "Apertura", 360., 0., 360.)],
        open: false,
    },
    ShapeDef { id: "cross", name: "Cruz", params: &[sp("th", "Grosor %", 34., 1., 100.), ROUND], open: false },
    ShapeDef {
        id: "arrow",
        name: "Flecha",
        params: &[sp("hd", "Punta %", 40., 5., 100.), sp("th", "Grosor %", 40., 1., 100.), ROUND],
        open: false,
    },
    ShapeDef { id: "chev", name: "Galón", params: &[sp("th", "Grosor %", 45., 5., 100.), ROUND], open: false },
    ShapeDef { id: "heart", name: "Corazón", params: &[], open: false },
    ShapeDef { id: "drop", name: "Gota", params: &[], open: false },
    ShapeDef { id: "bubble", name: "Globo de diálogo", params: &[sp("r", "Redondeo", 40., 0., 500.), sp("tl", "Posición del pico %", 25., 0., 100.)], open: false },
    ShapeDef {
        id: "gear",
        name: "Engranaje",
        params: &[sp("n", "Dientes", 10., 3., 40.), sp("dp", "Profundidad %", 18., 1., 60.), sp("in", "Hueco %", 35., 0., 90.)],
        open: false,
    },
    ShapeDef {
        id: "flower",
        name: "Flor",
        params: &[sp("n", "Pétalos", 6., 2., 24.), sp("in", "Profundidad %", 40., 0., 95.)],
        open: false,
    },
    ShapeDef { id: "line", name: "Línea", params: &[], open: true },
    ShapeDef { id: "arcl", name: "Arco", params: &[sp("a0", "Inicio", -90., -360., 360.), sp("sw", "Apertura", 180., 0., 360.)], open: true },
    ShapeDef { id: "wave", name: "Onda", params: &[sp("n", "Ciclos", 3., 0.5, 30.), sp("ph", "Fase", 0., -3600., 3600.)], open: true },
    ShapeDef { id: "spiral", name: "Espiral", params: &[sp("n", "Vueltas", 4., 0.25, 30.)], open: true },
];

pub fn def(id: &str) -> Option<&'static ShapeDef> {
    SHAPES.iter().find(|s| s.id == id)
}

/// Genera el trazado centrado en el origen. `g` resuelve parámetros por id.
pub fn build(id: &str, w: f64, h: f64, g: &dyn Fn(&str) -> f64) -> Path {
    let (x, y) = (w / 2., h / 2.);
    let r = g("r");
    let pt = |a: f64, rx: f64, ry: f64| -> P { [a.sin() * rx, -a.cos() * ry] };
    let tau = std::f64::consts::TAU;
    match id {
        "ellipse" => Path::ellipse(0., 0., x, y),
        "poly" => {
            let n = g("n").round().max(3.);
            let v: Vec<P> = (0..n as usize).map(|i| pt(tau * i as f64 / n, x, y)).collect();
            Path::rounded(&v, r)
        }
        "star" => {
            let n = g("n").round().max(3.);
            let k = g("in") / 100.;
            let v: Vec<P> = (0..n as usize * 2)
                .map(|i| {
                    let q = if i % 2 == 0 { 1. } else { k };
                    pt(tau * i as f64 / (2. * n), x * q, y * q)
                })
                .collect();
            Path::rounded(&v, r)
        }
        "tri" => Path::rounded(&[[-x + w * g("sk") / 100., -y], [x, y], [-x, y]], r),
        "para" => {
            let d = w * g("sk") / 100.;
            Path::rounded(&[[-x + d, -y], [x, -y], [x - d, y], [-x, y]], r)
        }
        "trap" => {
            let d = x * g("top") / 100.;
            Path::rounded(&[[-d, -y], [d, -y], [x, y], [-x, y]], r)
        }
        "pie" => {
            let sw = g("sw");
            if sw >= 359.99 {
                return Path::ellipse(0., 0., x, y);
            }
            let mut s = vec![Seg::M([0., 0.])];
            s.extend(Path::arc(x, y, g("a0"), sw, false).0);
            s.push(Seg::Z);
            Path(s)
        }
        "ring" => {
            let k = g("in") / 100.;
            let (a0, sw) = (g("a0"), g("sw"));
            let mut s = Path::arc(x, y, a0, sw.min(360.), true).0;
            let full = sw >= 359.99;
            if full {
                s.push(Seg::Z);
            }
            if k > 0. {
                s.extend(Path::arc(x * k, y * k, a0 + sw, -sw.min(360.), full).0);
            } else if !full {
                s.push(Seg::L([0., 0.]));
            }
            if !full || k > 0. {
                s.push(Seg::Z);
            }
            Path(s)
        }
        "cross" => {
            let t = w.min(h) * g("th") / 200.;
            Path::rounded(
                &[[-t, -y], [t, -y], [t, -t], [x, -t], [x, t], [t, t], [t, y], [-t, y], [-t, t], [-x, t], [-x, -t], [-t, -t]],
                r,
            )
        }
        "arrow" => {
            let (c, t) = (x - w * g("hd") / 100., y * g("th") / 100.);
            Path::rounded(&[[-x, -t], [c, -t], [c, -y], [x, 0.], [c, y], [c, t], [-x, t]], r)
        }
        "chev" => {
            let t = w * g("th") / 100.;
            Path::rounded(&[[-x, -y], [-x + t, -y], [x, 0.], [-x + t, y], [-x, y], [x - t, 0.]], r)
        }
        "heart" => {
            let c = |a: f64, b: f64| [a * x, b * y];
            Path(vec![
                Seg::M(c(0., 1.)),
                Seg::C(c(-0.35, 0.62), c(-1., 0.22), c(-1., -0.38)),
                Seg::C(c(-1., -0.78), c(-0.72, -1.), c(-0.48, -1.)),
                Seg::C(c(-0.25, -1.), c(-0.08, -0.84), c(0., -0.62)),
                Seg::C(c(0.08, -0.84), c(0.25, -1.), c(0.48, -1.)),
                Seg::C(c(0.72, -1.), c(1., -0.78), c(1., -0.38)),
                Seg::C(c(1., 0.22), c(0.35, 0.62), c(0., 1.)),
                Seg::Z,
            ])
        }
        "drop" => {
            let c = |a: f64, b: f64| [a * x, b * y];
            Path(vec![
                Seg::M(c(0., -1.)),
                Seg::C(c(0.3, -0.5), c(1., -0.05), c(1., 0.38)),
                Seg::C(c(1., 0.74), c(0.55, 1.), c(0., 1.)),
                Seg::C(c(-0.55, 1.), c(-1., 0.74), c(-1., 0.38)),
                Seg::C(c(-1., -0.05), c(-0.3, -0.5), c(0., -1.)),
                Seg::Z,
            ])
        }
        "bubble" => {
            let b = y - h * 0.2;
            let r = r.min(x).min((b + y) / 2.);
            let cx = -x + r + (w - 2. * r) * g("tl") / 100.;
            let d = (w * 0.06).min(((w - 2. * r) / 2.).max(0.));
            let cx = cx.clamp(-x + r + d, (x - r - d).max(-x + r + d));
            let q = r * 0.447_715_250_169;
            Path(vec![
                Seg::M([-x + r, -y]),
                Seg::L([x - r, -y]),
                Seg::C([x - q, -y], [x, -y + q], [x, -y + r]),
                Seg::L([x, b - r]),
                Seg::C([x, b - q], [x - q, b], [x - r, b]),
                Seg::L([cx + d, b]),
                Seg::L([cx - d, y]),
                Seg::L([cx - d, b]),
                Seg::L([-x + r, b]),
                Seg::C([-x + q, b], [-x, b - q], [-x, b - r]),
                Seg::L([-x, -y + r]),
                Seg::C([-x, -y + q], [-x + q, -y], [-x + r, -y]),
                Seg::Z,
            ])
        }
        "gear" => {
            let n = g("n").round().max(3.) as usize;
            let k = 1. - g("dp") / 100.;
            let st = tau / n as f64;
            let mut v = vec![];
            for i in 0..n {
                let a = st * i as f64;
                for (f, q) in [(-0.17, 1.), (0.17, 1.), (0.27, k), (0.73, k)] {
                    v.push(pt(a + st * f, x * q, y * q));
                }
            }
            let mut p = Path::poly(&v, true);
            let hole = g("in") / 100. * k;
            if hole > 0. {
                p.0.extend(Path::ellipse(0., 0., x * hole, y * hole).0);
            }
            p
        }
        "flower" => {
            let n = g("n").round().max(2.);
            let k = g("in") / 100.;
            let m = (n as usize) * 24;
            let v: Vec<P> = (0..m)
                .map(|i| {
                    let a = tau * i as f64 / m as f64;
                    let q = 1. - k * (1. - (a * n / 2.).cos().abs());
                    pt(a, x * q, y * q)
                })
                .collect();
            Path::poly(&v, true)
        }
        "line" => Path::poly(&[[-x, 0.], [x, 0.]], false),
        "arcl" => Path::arc(x, y, g("a0"), g("sw"), true),
        "wave" => {
            let n = g("n");
            let m = ((n * 24.).ceil() as usize).clamp(24, 900);
            let ph = g("ph").to_radians();
            let v: Vec<P> = (0..=m)
                .map(|i| {
                    let u = i as f64 / m as f64;
                    [-x + w * u, -(u * n * tau + ph).sin() * y]
                })
                .collect();
            Path::poly(&v, false)
        }
        "spiral" => {
            let n = g("n");
            let m = ((n * 40.).ceil() as usize).clamp(24, 1400);
            let v: Vec<P> = (0..=m)
                .map(|i| {
                    let u = i as f64 / m as f64;
                    pt(u * n * tau, x * u, y * u)
                })
                .collect();
            Path::poly(&v, false)
        }
        _ => Path::rounded(&[[-x, -y], [x, -y], [x, y], [-x, y]], r),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn todas_caben_en_su_caja() {
        for s in SHAPES {
            let g = |k: &str| s.params.iter().find(|p| p.id == k).map_or(0., |p| p.def);
            let b = build(s.id, 200., 100., &g).bounds().unwrap();
            assert!(b.iter().all(|v| v.is_finite()), "{}", s.id);
            assert!(b[0] >= -100.5 && b[1] >= -50.5 && b[2] <= 100.5 && b[3] <= 50.5, "{} {b:?}", s.id);
        }
    }
}
