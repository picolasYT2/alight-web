//! Propiedades animables: valor estático + fotogramas clave con curvas.

use serde::{Deserialize, Serialize};

/// Curva entre un fotograma clave y el siguiente.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Ease {
    Linear,
    Hold,
    /// Puntos de control de una Bézier cúbica (x en 0..1; y libre).
    Bezier(f64, f64, f64, f64),
    /// Rebotes al llegar: número de rebotes y amplitud.
    Bounce(f64, f64),
    /// Oscilación elástica: ciclos y amortiguación.
    Elastic(f64, f64),
    Steps(f64),
}

impl Ease {
    pub const SMOOTH: Ease = Ease::Bezier(0.42, 0., 0.58, 1.);

    pub fn eval(&self, x: f64) -> f64 {
        let x = x.clamp(0., 1.);
        match *self {
            Ease::Linear => x,
            Ease::Hold => {
                if x >= 1. {
                    1.
                } else {
                    0.
                }
            }
            Ease::Bezier(x1, y1, x2, y2) => bezier(x1, y1, x2, y2, x),
            Ease::Bounce(n, amp) => {
                if x >= 1. {
                    return 1.;
                }
                let n = n.round().clamp(1., 12.);
                // Parábolas sucesivas cuya altura decae con `amp`.
                let r = amp.clamp(0.05, 0.9).sqrt();
                let total = 0.5 + (1..=n as i32).map(|k| r.powi(k)).sum::<f64>();
                let mut p = x * total;
                if p < 0.5 {
                    return 4. * p * p;
                }
                p -= 0.5;
                for k in 1..=n as i32 {
                    let w = r.powi(k);
                    if p <= w {
                        let u = p / w * 2. - 1.;
                        return 1. - w * w * (1. - u * u);
                    }
                    p -= w;
                }
                1.
            }
            Ease::Elastic(cycles, damp) => {
                if x >= 1. {
                    return 1.;
                }
                let d = damp.clamp(0.5, 20.);
                1. - (-d * x).exp() * (1. - x) * (std::f64::consts::TAU * cycles * x).cos()
            }
            Ease::Steps(n) => {
                let n = n.round().max(1.);
                if x >= 1. {
                    1.
                } else {
                    (x * n).floor() / n
                }
            }
        }
    }
}

fn bezier(x1: f64, y1: f64, x2: f64, y2: f64, x: f64) -> f64 {
    if x <= 0. {
        return 0.;
    }
    if x >= 1. {
        return 1.;
    }
    let (x1, x2) = (x1.clamp(0., 1.), x2.clamp(0., 1.));
    let f = |a: f64, b: f64, t: f64| {
        let u = 1. - t;
        3. * u * u * t * a + 3. * u * t * t * b + t * t * t
    };
    let df = |a: f64, b: f64, t: f64| {
        let u = 1. - t;
        3. * u * u * a + 6. * u * t * (b - a) + 3. * t * t * (1. - b)
    };
    let mut t = x;
    for _ in 0..8 {
        let e = f(x1, x2, t) - x;
        if e.abs() < 1e-7 {
            return f(y1, y2, t);
        }
        let d = df(x1, x2, t);
        if d.abs() < 1e-6 {
            break;
        }
        t = (t - e / d).clamp(0., 1.);
    }
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..40 {
        t = (lo + hi) / 2.;
        if f(x1, x2, t) < x {
            lo = t
        } else {
            hi = t
        }
    }
    f(y1, y2, t)
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key {
    /// Milisegundos desde el inicio de la capa.
    pub t: f64,
    pub v: [f64; 4],
    pub e: Ease,
}

/// Comportamiento después del último fotograma clave.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeat {
    #[default]
    None,
    Loop,
    PingPong,
}

/// Propiedad de 1 a 4 componentes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Prop {
    pub n: u8,
    pub v: [f64; 4],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<Key>,
    #[serde(default)]
    pub rep: Repeat,
}

/// Tolerancia al ubicar un fotograma clave existente (ms).
pub const KEY_EPS: f64 = 4.;

impl Prop {
    pub fn new(v: &[f64]) -> Self {
        let mut a = [0.; 4];
        a[..v.len()].copy_from_slice(v);
        Prop { n: v.len() as u8, v: a, keys: vec![], rep: Repeat::None }
    }
    pub fn one(v: f64) -> Self {
        Self::new(&[v])
    }
    pub fn animated(&self) -> bool {
        !self.keys.is_empty()
    }
    pub fn at(&self, t: f64) -> [f64; 4] {
        let k = &self.keys;
        let (Some(first), Some(last)) = (k.first(), k.last()) else {
            return self.v;
        };
        let mut t = t;
        let span = last.t - first.t;
        if self.rep != Repeat::None && span > 1e-6 && t > last.t {
            let c = (t - first.t) / span;
            let f = c.fract();
            t = first.t
                + span * if self.rep == Repeat::PingPong && (c as i64) % 2 == 1 { 1. - f } else { f };
        }
        if t <= first.t {
            return first.v;
        }
        if t >= last.t {
            return last.v;
        }
        let i = k.partition_point(|q| q.t <= t);
        let (a, b) = (&k[i - 1], &k[i]);
        let x = a.e.eval((t - a.t) / (b.t - a.t).max(1e-9));
        let mut r = [0.; 4];
        for (j, o) in r.iter_mut().enumerate() {
            *o = a.v[j] + (b.v[j] - a.v[j]) * x;
        }
        r
    }
    pub fn f(&self, t: f64) -> f64 {
        self.at(t)[0]
    }
    pub fn key_at(&self, t: f64) -> Option<usize> {
        self.keys.iter().position(|k| (k.t - t).abs() <= KEY_EPS)
    }
    /// Cambia el valor: si hay animación, crea o actualiza el fotograma en `t`.
    pub fn set(&mut self, t: f64, v: [f64; 4]) {
        if self.keys.is_empty() {
            self.v = v;
        } else if let Some(i) = self.key_at(t) {
            self.keys[i].v = v;
        } else {
            self.insert(t, v);
        }
    }
    pub fn insert(&mut self, t: f64, v: [f64; 4]) {
        if let Some(i) = self.key_at(t) {
            self.keys[i].v = v;
            return;
        }
        let i = self.keys.partition_point(|k| k.t < t);
        // Hereda la curva del tramo que divide.
        let e = if i > 0 { self.keys[i - 1].e } else { Ease::Linear };
        self.keys.insert(i, Key { t, v, e });
    }
    pub fn toggle_key(&mut self, t: f64) -> bool {
        if let Some(i) = self.key_at(t) {
            let k = self.keys.remove(i);
            if self.keys.is_empty() {
                self.v = k.v;
            }
            false
        } else {
            let v = self.at(t);
            self.insert(t, v);
            true
        }
    }
    pub fn shift(&mut self, d: f64) {
        self.keys.iter_mut().for_each(|k| k.t += d);
    }
    pub fn scale_time(&mut self, f: f64) {
        self.keys.iter_mut().for_each(|k| k.t *= f);
    }
    pub fn clear_keys(&mut self, t: f64) {
        self.v = self.at(t);
        self.keys.clear();
    }
    /// Índice del fotograma que inicia el tramo que contiene `t`.
    pub fn segment(&self, t: f64) -> Option<usize> {
        if self.keys.len() < 2 {
            return None;
        }
        let i = self.keys.partition_point(|k| k.t <= t + KEY_EPS);
        Some(i.saturating_sub(1).min(self.keys.len() - 2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn curvas_empiezan_y_terminan_bien() {
        for e in [
            Ease::Linear,
            Ease::Hold,
            Ease::SMOOTH,
            Ease::Bezier(0.2, -0.6, 0.1, 1.8),
            Ease::Bounce(3., 0.4),
            Ease::Elastic(3., 5.),
            Ease::Steps(4.),
        ] {
            assert!(e.eval(0.).abs() < 1e-9, "{e:?}");
            assert!((e.eval(1.) - 1.).abs() < 1e-9, "{e:?}");
            let salto = (0..1000)
                .map(|i| (e.eval((i + 1) as f64 / 1000.) - e.eval(i as f64 / 1000.)).abs())
                .fold(0., f64::max);
            if !matches!(e, Ease::Hold | Ease::Steps(_)) {
                assert!(salto < 0.05, "discontinuidad {e:?} {salto}");
            }
        }
        assert!((Ease::SMOOTH.eval(0.5) - 0.5).abs() < 1e-6);
    }
    #[test]
    fn claves_y_repeticion() {
        let mut p = Prop::one(5.);
        p.toggle_key(0.);
        p.set(1000., [15., 0., 0., 0.]);
        assert_eq!(p.f(500.), 10.);
        assert_eq!(p.f(5000.), 15.);
        p.rep = Repeat::Loop;
        assert!((p.f(1250.) - 7.5).abs() < 1e-9);
        p.rep = Repeat::PingPong;
        assert!((p.f(1250.) - 12.5).abs() < 1e-9);
        p.toggle_key(0.);
        p.toggle_key(1000.);
        assert_eq!((p.animated(), p.v[0]), (false, 15.));
    }
}
