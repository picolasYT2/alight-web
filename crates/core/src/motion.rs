//! Efectos de movimiento: modifican la transformación en lugar de los píxeles,
//! por lo que no cuestan pasadas de GPU y respetan el desenfoque de movimiento.

use crate::math::hash01;
use crate::model::{Effect, Layer};

#[derive(Clone, Copy, Debug)]
pub struct Motion {
    pub pos: [f64; 3],
    pub rot: [f64; 3],
    pub scale: [f64; 2],
    pub alpha: f64,
}
impl Default for Motion {
    fn default() -> Self {
        Motion { pos: [0.; 3], rot: [0.; 3], scale: [1.; 2], alpha: 1. }
    }
}

/// Ruido suave en -1..1.
fn wander(seed: u64, x: f64) -> f64 {
    let i = x.floor();
    let f = x - i;
    let h = |k: f64| hash01(seed.wrapping_mul(7919).wrapping_add(k as i64 as u64)) * 2. - 1.;
    let u = f * f * (3. - 2. * f);
    h(i) + (h(i + 1.) - h(i)) * u
}

pub fn eval(l: &Layer, t: f64) -> Motion {
    let mut m = Motion::default();
    for (i, e) in l.effects.iter().enumerate() {
        if e.on && crate::fx::get(&e.kind).is_some_and(|d| d.motion) {
            one(&mut m, e, t, l.dur(), i as u64 * 101 + 1);
        }
    }
    m
}

fn one(m: &mut Motion, e: &Effect, t: f64, dur: f64, salt: u64) {
    let g = |k: &str| e.params.get(k).map_or(0., |p| p.f(t));
    let pt = |k: &str| e.params.get(k).map_or([0.; 4], |p| p.at(t));
    let s = t / 1000.;
    let tau = std::f64::consts::TAU;
    let seed = salt + g("sd") as u64 * 13;
    let k = g("amt") / 100.;
    match e.kind.as_str() {
        "mv_shake" => {
            let x = s * g("freq");
            m.pos[0] += wander(seed, x) * g("dx") * k;
            m.pos[1] += wander(seed + 1, x) * g("dy") * k;
            m.rot[2] += wander(seed + 2, x) * g("ang") * k;
            let z = 1. + wander(seed + 3, x) * g("zm") / 100. * k;
            m.scale = m.scale.map(|v| v * z);
        }
        "mv_jitter" => {
            let n = (s * g("freq")).floor();
            m.pos[0] += (hash01(seed + n as u64 * 3) * 2. - 1.) * g("dx") * k;
            m.pos[1] += (hash01(seed + n as u64 * 3 + 1) * 2. - 1.) * g("dy") * k;
            m.rot[2] += (hash01(seed + n as u64 * 3 + 2) * 2. - 1.) * g("ang") * k;
        }
        "mv_sway" => {
            let a = (s * g("freq") + g("ph") / 360.) * tau;
            let w = match g("wave") as i32 {
                1 => (2. / std::f64::consts::PI) * a.sin().asin(),
                2 => a.sin().signum(),
                _ => a.sin(),
            } * (-g("dec") / 100. * s * 3.).exp();
            let d = g("ang").to_radians();
            m.pos[0] += d.cos() * w * g("dist");
            m.pos[1] += d.sin() * w * g("dist");
            m.rot[2] += w * g("turn");
        }
        "mv_spin" => {
            m.rot[0] += g("rx") * s;
            m.rot[1] += g("ry") * s;
            m.rot[2] += g("rz") * s;
        }
        "mv_pulse" => {
            let u = (s * g("freq")).fract();
            // Golpe rápido y caída exponencial, como un latido.
            let w = if u < 0.12 { u / 0.12 } else { (-(u - 0.12) * g("fall") / 10.).exp() };
            m.scale = m.scale.map(|v| v * (1. + w * k));
        }
        "mv_blink" => {
            let u = (s * g("freq")).fract() * 100.;
            let lo = g("min") / 100.;
            let on = if g("soft") > 0.5 {
                0.5 + 0.5 * (u / 100. * tau).cos()
            } else {
                (u < g("duty")) as i32 as f64
            };
            m.alpha *= lo + (1. - lo) * on;
        }
        "mv_orbit" => {
            let a = (s * g("freq") + g("ph") / 360.) * tau;
            m.pos[0] += a.cos() * g("rx");
            m.pos[1] += a.sin() * g("ry");
            m.pos[2] += a.sin() * g("rz");
        }
        "mv_hop" => {
            let u = (s * g("freq")).fract();
            let h = 4. * u * (1. - u);
            m.pos[1] -= h * g("dist");
            let q = (1. - h).powi(8) * g("sq") / 100.;
            m.scale[0] *= 1. + q;
            m.scale[1] *= 1. - q;
        }
        "mv_drift" => {
            let u = (t / dur.max(1.)).clamp(0., 1.) - 0.5;
            let p = pt("to");
            m.pos[0] += p[0] * u;
            m.pos[1] += p[1] * u;
            let z = 1. + g("zm") / 100. * (u + 0.5);
            m.scale = m.scale.map(|v| v * z);
            m.rot[2] += g("ang") * u;
        }
        "mv_in" | "mv_out" => {
            let d = g("len").max(1.);
            let x = if e.kind == "mv_in" { t / d } else { (dur - t) / d }.clamp(0., 1.);
            let c = 1. - x;
            let soft = 1. - c * c * c;
            let back = 1. + 2.7 * (x - 1.).powi(3) + 1.7 * (x - 1.).powi(2);
            let q = if g("curve") > 0.5 { back } else { soft };
            let far = (1. - q) * g("dist");
            match g("style") as i32 {
                0 => {}
                1 => m.pos[1] += far,
                2 => m.pos[1] -= far,
                3 => m.pos[0] += far,
                4 => m.pos[0] -= far,
                5 => m.scale = m.scale.map(|v| v * q.max(0.)),
                6 => m.scale = m.scale.map(|v| v * (1. + (1. - q) * 1.5)),
                7 => {
                    m.rot[2] -= (1. - q) * 180.;
                    m.scale = m.scale.map(|v| v * q.max(0.));
                }
                8 => m.rot[1] += (1. - q) * 90.,
                _ => m.rot[0] += (1. - q) * 90.,
            }
            if g("fade") > 0.5 {
                m.alpha *= (x * 1.6).min(1.);
            }
        }
        _ => {}
    }
}
