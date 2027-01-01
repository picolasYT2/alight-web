//! Trazados Bézier: construcción, aplanado, longitud, recorte y suavizado.

use serde::{Deserialize, Serialize};

pub type P = [f64; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    M(P),
    L(P),
    C(P, P, P),
    Z,
}

/// Nodo editable: punto y tiradores relativos.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub p: P,
    #[serde(default)]
    pub i: P,
    #[serde(default)]
    pub o: P,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Contour {
    pub nodes: Vec<Node>,
    pub closed: bool,
}

const KAPPA: f64 = 0.552_284_749_830_793_6;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path(pub Vec<Seg>);

fn lerp(a: P, b: P, t: f64) -> P {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}
fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

impl Path {
    pub fn poly(pts: &[P], closed: bool) -> Self {
        let mut s: Vec<Seg> =
            pts.iter().enumerate().map(|(i, &p)| if i == 0 { Seg::M(p) } else { Seg::L(p) }).collect();
        if closed && !pts.is_empty() {
            s.push(Seg::Z);
        }
        Path(s)
    }
    pub fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64) -> Self {
        let (kx, ky) = (rx * KAPPA, ry * KAPPA);
        Path(vec![
            Seg::M([cx, cy - ry]),
            Seg::C([cx + kx, cy - ry], [cx + rx, cy - ky], [cx + rx, cy]),
            Seg::C([cx + rx, cy + ky], [cx + kx, cy + ry], [cx, cy + ry]),
            Seg::C([cx - kx, cy + ry], [cx - rx, cy + ky], [cx - rx, cy]),
            Seg::C([cx - rx, cy - ky], [cx - kx, cy - ry], [cx, cy - ry]),
            Seg::Z,
        ])
    }
    /// Polígono con esquinas redondeadas (radio limitado a la mitad de cada lado).
    pub fn rounded(pts: &[P], r: f64) -> Self {
        let n = pts.len();
        if r <= 0.01 || n < 3 {
            return Self::poly(pts, true);
        }
        let mut s = Vec::with_capacity(n * 2 + 1);
        for i in 0..n {
            let (a, b, c) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
            let (la, lc) = (dist(a, b).max(1e-9), dist(b, c).max(1e-9));
            let cos = ((a[0] - b[0]) * (c[0] - b[0]) + (a[1] - b[1]) * (c[1] - b[1])) / (la * lc);
            let half = (cos.clamp(-1., 1.).acos() / 2.).max(1e-3);
            let d = (r / half.tan()).min(la / 2.).min(lc / 2.);
            let (p0, p1) = (lerp(b, a, d / la), lerp(b, c, d / lc));
            // Aproxima el arco: el factor depende del ángulo que gira la esquina.
            let turn = std::f64::consts::PI - 2. * half;
            let k = 4. / 3. * (turn / 4.).tan() * half.tan();
            s.push(if i == 0 { Seg::M(p0) } else { Seg::L(p0) });
            s.push(Seg::C(lerp(p0, b, k), lerp(p1, b, k), p1));
        }
        s.push(Seg::Z);
        Path(s)
    }
    /// Arco elíptico en grados (0° = arriba, sentido horario).
    pub fn arc(rx: f64, ry: f64, from: f64, sweep: f64, start: bool) -> Self {
        let n = (sweep.abs() / 45.).ceil().max(1.) as usize;
        let da = (sweep / n as f64).to_radians();
        let k = 4. / 3. * (da / 4.).tan();
        let pt = |a: f64| [a.sin() * rx, -a.cos() * ry];
        let tg = |a: f64| [a.cos() * rx, a.sin() * ry];
        let mut a = from.to_radians();
        let mut s = vec![if start { Seg::M(pt(a)) } else { Seg::L(pt(a)) }];
        for _ in 0..n {
            let b = a + da;
            let (p0, t0, p1, t1) = (pt(a), tg(a), pt(b), tg(b));
            s.push(Seg::C(
                [p0[0] + t0[0] * k, p0[1] + t0[1] * k],
                [p1[0] - t1[0] * k, p1[1] - t1[1] * k],
                p1,
            ));
            a = b;
        }
        Path(s)
    }
    pub fn from_contours(cs: &[Contour]) -> Self {
        let mut s = vec![];
        for c in cs {
            let Some(f) = c.nodes.first() else { continue };
            s.push(Seg::M(f.p));
            let n = c.nodes.len();
            for i in 1..n + c.closed as usize {
                let (a, b) = (&c.nodes[i - 1], &c.nodes[i % n]);
                if a.o == [0., 0.] && b.i == [0., 0.] {
                    s.push(Seg::L(b.p));
                } else {
                    s.push(Seg::C(
                        [a.p[0] + a.o[0], a.p[1] + a.o[1]],
                        [b.p[0] + b.i[0], b.p[1] + b.i[1]],
                        b.p,
                    ));
                }
            }
            if c.closed {
                s.push(Seg::Z);
            }
        }
        Path(s)
    }
    pub fn to_contours(&self) -> Vec<Contour> {
        let mut out: Vec<Contour> = vec![];
        for s in &self.0 {
            match *s {
                Seg::M(p) => out.push(Contour {
                    nodes: vec![Node { p, i: [0., 0.], o: [0., 0.] }],
                    closed: false,
                }),
                Seg::L(p) => {
                    if let Some(c) = out.last_mut() {
                        c.nodes.push(Node { p, i: [0., 0.], o: [0., 0.] })
                    }
                }
                Seg::C(a, b, p) => {
                    if let Some(l) = out.last_mut().and_then(|c| {
                        c.nodes.push(Node { p, i: [b[0] - p[0], b[1] - p[1]], o: [0., 0.] });
                        let n = c.nodes.len();
                        c.nodes.get_mut(n - 2)
                    }) {
                        l.o = [a[0] - l.p[0], a[1] - l.p[1]];
                    }
                }
                Seg::Z => {
                    if let Some(c) = out.last_mut() {
                        c.closed = true;
                        let n = c.nodes.len();
                        if n > 2 && dist(c.nodes[0].p, c.nodes[n - 1].p) < 1e-6 {
                            let l = c.nodes.pop().unwrap();
                            c.nodes[0].i = l.i;
                        }
                    }
                }
            }
        }
        out
    }
    pub fn flatten(&self, tol: f64) -> Vec<(Vec<P>, bool)> {
        let mut out: Vec<(Vec<P>, bool)> = vec![];
        for s in &self.0 {
            match *s {
                Seg::M(p) => out.push((vec![p], false)),
                Seg::L(p) => {
                    if let Some(c) = out.last_mut() {
                        c.0.push(p)
                    }
                }
                Seg::C(a, b, e) => {
                    let Some(c) = out.last_mut() else { continue };
                    let p0 = *c.0.last().unwrap();
                    let d = dist(p0, a) + dist(a, b) + dist(b, e);
                    let n = ((d / tol.max(1e-3)).sqrt().ceil() as usize).clamp(4, 96);
                    for i in 1..=n {
                        let t = i as f64 / n as f64;
                        let (q0, q1, q2) = (lerp(p0, a, t), lerp(a, b, t), lerp(b, e, t));
                        c.0.push(lerp(lerp(q0, q1, t), lerp(q1, q2, t), t));
                    }
                }
                Seg::Z => {
                    if let Some(c) = out.last_mut() {
                        c.1 = true;
                        let f = c.0[0];
                        if dist(f, *c.0.last().unwrap()) > 1e-9 {
                            c.0.push(f);
                        }
                    }
                }
            }
        }
        out
    }
    /// Recorta el trazado entre fracciones de su longitud (0..1), con desplazamiento cíclico.
    pub fn trim(&self, start: f64, end: f64, offset: f64) -> Path {
        let (a, b) = (start.min(end).clamp(0., 1.), start.max(end).clamp(0., 1.));
        if b - a >= 1. - 1e-9 {
            return self.clone();
        }
        let lines = self.flatten(0.5);
        let len = |l: &[P]| l.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>();
        let total: f64 = lines.iter().map(|l| len(&l.0)).sum();
        if b - a <= 1e-9 || total <= 0. {
            return Path::default();
        }
        let o = offset.rem_euclid(1.);
        let (s, e) = (a + o, b + o);
        let mut ranges = vec![];
        if s >= 1. {
            ranges.push((s - 1., e - 1.));
        } else if e > 1. {
            ranges.push((s, 1.));
            ranges.push((0., e - 1.));
        } else {
            ranges.push((s, e));
        }
        let mut out = vec![];
        for (ra, rb) in ranges {
            let (ra, rb) = (ra * total, rb * total);
            let mut pos = 0.;
            for (l, _) in &lines {
                let mut open = false;
                for w in l.windows(2) {
                    let d = dist(w[0], w[1]);
                    let (p0, p1) = (pos, pos + d);
                    pos = p1;
                    if d < 1e-12 || p1 <= ra || p0 >= rb {
                        continue;
                    }
                    if !open {
                        out.push(Seg::M(lerp(w[0], w[1], ((ra - p0) / d).max(0.))));
                        open = true;
                    }
                    out.push(Seg::L(lerp(w[0], w[1], ((rb - p0) / d).min(1.))));
                }
            }
        }
        Path(out)
    }
    /// Caja envolvente `[x0, y0, x1, y1]`.
    pub fn bounds(&self) -> Option<[f64; 4]> {
        let mut r: Option<[f64; 4]> = None;
        for p in self.flatten(1.).into_iter().flat_map(|l| l.0) {
            let b = r.get_or_insert([p[0], p[1], p[0], p[1]]);
            b[0] = b[0].min(p[0]);
            b[1] = b[1].min(p[1]);
            b[2] = b[2].max(p[0]);
            b[3] = b[3].max(p[1]);
        }
        r
    }
    pub fn map(&self, f: impl Fn(P) -> P) -> Path {
        Path(
            self.0
                .iter()
                .map(|s| match *s {
                    Seg::M(p) => Seg::M(f(p)),
                    Seg::L(p) => Seg::L(f(p)),
                    Seg::C(a, b, c) => Seg::C(f(a), f(b), f(c)),
                    Seg::Z => Seg::Z,
                })
                .collect(),
        )
    }
    /// Datos de trazado SVG (subconjunto M/L/C/Z absoluto).
    pub fn to_svg(&self) -> String {
        let mut s = String::new();
        for g in &self.0 {
            match g {
                Seg::M(p) => s += &format!("M{:.3} {:.3}", p[0], p[1]),
                Seg::L(p) => s += &format!("L{:.3} {:.3}", p[0], p[1]),
                Seg::C(a, b, c) => {
                    s += &format!(
                        "C{:.3} {:.3} {:.3} {:.3} {:.3} {:.3}",
                        a[0], a[1], b[0], b[1], c[0], c[1]
                    )
                }
                Seg::Z => s.push('Z'),
            }
        }
        s
    }
    /// Interpreta datos de trazado SVG completos (M L H V C S Q T A Z, abs. y rel.).
    pub fn from_svg(d: &str) -> Option<Path> {
        let b = d.as_bytes();
        let mut i = 0;
        let mut out = vec![];
        let (mut cur, mut start): (P, P) = ([0., 0.], [0., 0.]);
        let mut cmd = 0u8;
        let mut ctrl: Option<(u8, P)> = None;
        fn skip(b: &[u8], i: &mut usize) {
            while *i < b.len() && (b[*i].is_ascii_whitespace() || b[*i] == b',') {
                *i += 1;
            }
        }
        fn num(b: &[u8], i: &mut usize) -> Option<f64> {
            skip(b, i);
            let s = *i;
            if *i < b.len() && (b[*i] == b'-' || b[*i] == b'+') {
                *i += 1;
            }
            let (mut dot, mut ex) = (false, false);
            while *i < b.len() {
                match b[*i] {
                    b'0'..=b'9' => {}
                    b'.' if !dot && !ex => dot = true,
                    b'e' | b'E' if !ex => {
                        ex = true;
                        if *i + 1 < b.len() && (b[*i + 1] == b'-' || b[*i + 1] == b'+') {
                            *i += 1;
                        }
                    }
                    _ => break,
                }
                *i += 1;
            }
            std::str::from_utf8(&b[s..*i]).ok()?.parse().ok().filter(|v: &f64| v.is_finite())
        }
        fn flag(b: &[u8], i: &mut usize) -> Option<bool> {
            skip(b, i);
            let c = *b.get(*i)?;
            *i += 1;
            (c == b'0' || c == b'1').then_some(c == b'1')
        }
        loop {
            skip(b, &mut i);
            if i >= b.len() {
                break;
            }
            if b[i].is_ascii_alphabetic() {
                cmd = b[i];
                i += 1;
            } else if cmd == 0 || cmd.eq_ignore_ascii_case(&b'z') {
                return None;
            }
            let rel = cmd.is_ascii_lowercase();
            let o = if rel { cur } else { [0., 0.] };
            let pt = |i: &mut usize| Some([num(b, i)? + o[0], num(b, i)? + o[1]]);
            let up = cmd.to_ascii_uppercase();
            let mirror = |kind: u8| match ctrl {
                Some((k, c)) if k == kind => [2. * cur[0] - c[0], 2. * cur[1] - c[1]],
                _ => cur,
            };
            let mut next = None;
            match up {
                b'M' => {
                    cur = pt(&mut i)?;
                    start = cur;
                    out.push(Seg::M(cur));
                    cmd = if rel { b'l' } else { b'L' };
                }
                b'L' => {
                    cur = pt(&mut i)?;
                    out.push(Seg::L(cur));
                }
                b'H' => {
                    cur[0] = num(b, &mut i)? + o[0];
                    out.push(Seg::L(cur));
                }
                b'V' => {
                    cur[1] = num(b, &mut i)? + o[1];
                    out.push(Seg::L(cur));
                }
                b'C' | b'S' => {
                    let a = if up == b'C' { pt(&mut i)? } else { mirror(b'C') };
                    let (c, e) = (pt(&mut i)?, pt(&mut i)?);
                    out.push(Seg::C(a, c, e));
                    next = Some((b'C', c));
                    cur = e;
                }
                b'Q' | b'T' => {
                    let q = if up == b'Q' { pt(&mut i)? } else { mirror(b'Q') };
                    let e = pt(&mut i)?;
                    out.push(Seg::C(lerp(cur, q, 2. / 3.), lerp(e, q, 2. / 3.), e));
                    next = Some((b'Q', q));
                    cur = e;
                }
                b'A' => {
                    let (rx, ry, rot) = (num(b, &mut i)?, num(b, &mut i)?, num(b, &mut i)?);
                    let (large, sweep) = (flag(b, &mut i)?, flag(b, &mut i)?);
                    let e = [num(b, &mut i)? + o[0], num(b, &mut i)? + o[1]];
                    svg_arc(&mut out, cur, e, rx.abs(), ry.abs(), rot, large, sweep);
                    cur = e;
                }
                b'Z' => {
                    out.push(Seg::Z);
                    cur = start;
                }
                _ => return None,
            }
            ctrl = next;
        }
        Some(Path(out))
    }
}

#[allow(clippy::too_many_arguments)]
fn svg_arc(out: &mut Vec<Seg>, a: P, b: P, mut rx: f64, mut ry: f64, rot: f64, large: bool, sweep: bool) {
    if rx < 1e-9 || ry < 1e-9 || dist(a, b) < 1e-12 {
        out.push(Seg::L(b));
        return;
    }
    let (sn, cs) = rot.to_radians().sin_cos();
    let (dx, dy) = ((a[0] - b[0]) / 2., (a[1] - b[1]) / 2.);
    let (x1, y1) = (cs * dx + sn * dy, -sn * dx + cs * dy);
    let l = (x1 / rx).powi(2) + (y1 / ry).powi(2);
    if l > 1. {
        rx *= l.sqrt();
        ry *= l.sqrt();
    }
    let den = (rx * y1).powi(2) + (ry * x1).powi(2);
    let k = (((rx * ry).powi(2) - den) / den).max(0.).sqrt() * if large == sweep { -1. } else { 1. };
    let (cx1, cy1) = (k * rx * y1 / ry, -k * ry * x1 / rx);
    let c = [
        cs * cx1 - sn * cy1 + (a[0] + b[0]) / 2.,
        sn * cx1 + cs * cy1 + (a[1] + b[1]) / 2.,
    ];
    let t1 = ((y1 - cy1) / ry).atan2((x1 - cx1) / rx);
    let t2 = ((-y1 - cy1) / ry).atan2((-x1 - cx1) / rx);
    let mut d = t2 - t1;
    if sweep && d < 0. {
        d += std::f64::consts::TAU;
    } else if !sweep && d > 0. {
        d -= std::f64::consts::TAU;
    }
    let n = (d.abs() / std::f64::consts::FRAC_PI_4).ceil().max(1.);
    let (da, mut t) = (d / n, t1);
    let kk = 4. / 3. * (da / 4.).tan();
    let pt = |x: f64, y: f64| [cs * rx * x - sn * ry * y + c[0], sn * rx * x + cs * ry * y + c[1]];
    for _ in 0..n as usize {
        let u = t + da;
        out.push(Seg::C(
            pt(t.cos() - kk * t.sin(), t.sin() + kk * t.cos()),
            pt(u.cos() + kk * u.sin(), u.sin() - kk * u.cos()),
            pt(u.cos(), u.sin()),
        ));
        t = u;
    }
}

/// Convierte un trazo a mano alzada en nodos suaves: simplifica
/// (Douglas-Peucker) y calcula tiradores tipo Catmull-Rom.
pub fn smooth_stroke(pts: &[P], tol: f64) -> Contour {
    fn rdp(p: &[P], tol: f64, keep: &mut [bool], off: usize) {
        if p.len() < 3 {
            return;
        }
        let (a, b) = (p[0], p[p.len() - 1]);
        let l = dist(a, b);
        let (mut im, mut dm) = (0, 0.);
        for (i, q) in p.iter().enumerate().take(p.len() - 1).skip(1) {
            let d = if l < 1e-9 {
                dist(a, *q)
            } else {
                ((b[0] - a[0]) * (a[1] - q[1]) - (a[0] - q[0]) * (b[1] - a[1])).abs() / l
            };
            if d > dm {
                (im, dm) = (i, d);
            }
        }
        if dm > tol {
            keep[off + im] = true;
            rdp(&p[..=im], tol, keep, off);
            rdp(&p[im..], tol, keep, off + im);
        }
    }
    let mut keep = vec![false; pts.len()];
    if let (Some(a), true) = (keep.first_mut(), !pts.is_empty()) {
        *a = true;
    }
    if let Some(b) = keep.last_mut() {
        *b = true;
    }
    rdp(pts, tol, &mut keep, 0);
    let k: Vec<P> = pts.iter().zip(&keep).filter(|x| *x.1).map(|x| *x.0).collect();
    let n = k.len();
    let nodes = (0..n)
        .map(|j| {
            if j == 0 || j + 1 == n {
                return Node { p: k[j], i: [0., 0.], o: [0., 0.] };
            }
            let (a, p, b) = (k[j - 1], k[j], k[j + 1]);
            let (da, db) = (dist(a, p), dist(p, b));
            let l = dist(a, b).max(1e-9);
            let u = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
            Node { p, i: [-u[0] * da / 3., -u[1] * da / 3.], o: [u[0] * db / 3., u[1] * db / 3.] }
        })
        .collect();
    Contour { nodes, closed: false }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn largo(p: &Path) -> f64 {
        p.flatten(0.05).iter().flat_map(|l| l.0.windows(2)).map(|w| dist(w[0], w[1])).sum()
    }
    #[test]
    fn recorte_conserva_longitud() {
        let c = Path::ellipse(0., 0., 100., 100.);
        let l = largo(&c);
        assert!((l - std::f64::consts::TAU * 100.).abs() < 1.);
        for (a, b, o) in [(0.1, 0.6, 0.), (0., 0.3, 0.9), (0.5, 1., 0.5), (0.2, 0.4, -0.7)] {
            assert!((largo(&c.trim(a, b, o)) / l - (b - a)).abs() < 0.01);
        }
        assert!(c.trim(0.3, 0.3, 0.).0.is_empty());
    }
    #[test]
    fn svg_ida_y_vuelta() {
        let p = Path::from_svg("m10 10h20v20q5 5-10 10t-4 2s1 1 2 2a5 5 0 1 0 3-3z").unwrap();
        let q = Path::from_svg(&p.to_svg()).unwrap();
        assert!((largo(&p) - largo(&q)).abs() < 0.1);
        let a = Path::from_svg("M0 0A50 50 0 1 1 0 0.01Z").unwrap();
        assert!((largo(&a) - std::f64::consts::TAU * 50.).abs() < 1.);
        assert!(Path::from_svg("M0 0 X").is_none());
        let r = Path::from_contours(&p.to_contours());
        assert!((largo(&p) - largo(&r)).abs() < 0.5);
    }
    #[test]
    fn suavizado_simplifica() {
        let pts: Vec<P> = (0..200).map(|i| [i as f64, (i as f64 / 20.).sin() * 40.]).collect();
        let c = smooth_stroke(&pts, 1.);
        assert!(c.nodes.len() < 50 && c.nodes.len() > 5);
        assert!(smooth_stroke(&[], 1.).nodes.is_empty());
    }
}
