//! Matrices 4×4 (columnas) y utilidades numéricas.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat4(pub [f64; 16]);

impl Default for Mat4 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Mat4 {
    pub const IDENTITY: Mat4 = Mat4([
        1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
    ]);

    pub fn translate(x: f64, y: f64, z: f64) -> Self {
        let mut m = Self::IDENTITY;
        m.0[12] = x;
        m.0[13] = y;
        m.0[14] = z;
        m
    }
    pub fn scale(x: f64, y: f64, z: f64) -> Self {
        let mut m = Self::IDENTITY;
        m.0[0] = x;
        m.0[5] = y;
        m.0[10] = z;
        m
    }
    pub fn rot_z(deg: f64) -> Self {
        let (s, c) = deg.to_radians().sin_cos();
        let mut m = Self::IDENTITY;
        m.0[0] = c;
        m.0[1] = s;
        m.0[4] = -s;
        m.0[5] = c;
        m
    }
    pub fn rot_x(deg: f64) -> Self {
        let (s, c) = deg.to_radians().sin_cos();
        let mut m = Self::IDENTITY;
        m.0[5] = c;
        m.0[6] = s;
        m.0[9] = -s;
        m.0[10] = c;
        m
    }
    pub fn rot_y(deg: f64) -> Self {
        let (s, c) = deg.to_radians().sin_cos();
        let mut m = Self::IDENTITY;
        m.0[0] = c;
        m.0[2] = -s;
        m.0[8] = s;
        m.0[10] = c;
        m
    }
    /// Inclinación en grados sobre X e Y.
    pub fn skew(x: f64, y: f64) -> Self {
        let mut m = Self::IDENTITY;
        m.0[4] = x.clamp(-89., 89.).to_radians().tan();
        m.0[1] = y.clamp(-89., 89.).to_radians().tan();
        m
    }
    pub fn mul(&self, o: &Mat4) -> Mat4 {
        let (a, b) = (&self.0, &o.0);
        let mut r = [0.; 16];
        for c in 0..4 {
            for l in 0..4 {
                r[c * 4 + l] = (0..4).map(|k| a[k * 4 + l] * b[c * 4 + k]).sum();
            }
        }
        Mat4(r)
    }
    pub fn apply(&self, x: f64, y: f64, z: f64, w: f64) -> [f64; 4] {
        let m = &self.0;
        [0, 1, 2, 3].map(|i| m[i] * x + m[4 + i] * y + m[8 + i] * z + m[12 + i] * w)
    }
    /// Proyecta un punto del plano z=0 con división de perspectiva.
    /// `None` si queda detrás de la cámara.
    pub fn project(&self, x: f64, y: f64) -> Option<[f64; 2]> {
        let v = self.apply(x, y, 0., 1.);
        (v[3] > 1e-6).then(|| [v[0] / v[3], v[1] / v[3]])
    }
    /// Homografía 3×3 (filas) del plano z=0.
    pub fn plane(&self) -> [[f64; 3]; 3] {
        let m = &self.0;
        [
            [m[0], m[4], m[12]],
            [m[1], m[5], m[13]],
            [m[3], m[7], m[15]],
        ]
    }
    /// Punto local del plano z=0 que se proyecta en `(x, y)`.
    pub fn unproject(&self, x: f64, y: f64) -> Option<[f64; 2]> {
        let i = inv3(self.plane())?;
        let w = i[2][0] * x + i[2][1] * y + i[2][2];
        if w.abs() < 1e-12 {
            return None;
        }
        Some([
            (i[0][0] * x + i[0][1] * y + i[0][2]) / w,
            (i[1][0] * x + i[1][1] * y + i[1][2]) / w,
        ])
    }
    pub fn inverse(&self) -> Option<Mat4> {
        // Gauss-Jordan con pivoteo parcial.
        let mut a = [[0f64; 8]; 4];
        for (r, row) in a.iter_mut().enumerate() {
            for c in 0..4 {
                row[c] = self.0[c * 4 + r];
            }
            row[4 + r] = 1.;
        }
        for i in 0..4 {
            let p = (i..4).max_by(|&x, &y| a[x][i].abs().total_cmp(&a[y][i].abs()))?;
            if a[p][i].abs() < 1e-14 {
                return None;
            }
            a.swap(i, p);
            let d = a[i][i];
            a[i].iter_mut().for_each(|v| *v /= d);
            for r in 0..4 {
                if r != i {
                    let f = a[r][i];
                    let base = a[i];
                    a[r].iter_mut().zip(base).for_each(|(v, b)| *v -= f * b);
                }
            }
        }
        let mut m = [0.; 16];
        for r in 0..4 {
            for c in 0..4 {
                m[c * 4 + r] = a[r][4 + c];
            }
        }
        Some(Mat4(m))
    }
    pub fn to_f32(&self) -> [f32; 16] {
        self.0.map(|v| v as f32)
    }
}

pub fn inv3(m: [[f64; 3]; 3]) -> Option<[[f64; 3]; 3]> {
    let c = |a: usize, b: usize, d: usize, e: usize| m[a][b] * m[d][e] - m[a][e] * m[d][b];
    let det = m[0][0] * c(1, 1, 2, 2) - m[0][1] * c(1, 0, 2, 2) + m[0][2] * c(1, 0, 2, 1);
    if det.abs() < 1e-14 {
        return None;
    }
    let k = 1. / det;
    Some([
        [c(1, 1, 2, 2) * k, -c(0, 1, 2, 2) * k, c(0, 1, 1, 2) * k],
        [-c(1, 0, 2, 2) * k, c(0, 0, 2, 2) * k, -c(0, 0, 1, 2) * k],
        [c(1, 0, 2, 1) * k, -c(0, 0, 2, 1) * k, c(0, 0, 1, 1) * k],
    ])
}

/// Generador determinista (SplitMix64): mismo resultado en vista previa y exportación.
pub fn hash01(seed: u64) -> f64 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

pub fn parse_color(s: &str) -> Option<[f64; 4]> {
    let h = s.trim().strip_prefix('#')?;
    let b = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok().map(|v| v as f64 / 255.);
    match h.len() {
        6 => Some([b(0)?, b(2)?, b(4)?, 1.]),
        8 => Some([b(0)?, b(2)?, b(4)?, b(6)?]),
        _ => None,
    }
}

pub fn hex(c: &[f64]) -> String {
    let b = |v: f64| (v.clamp(0., 1.) * 255.).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inversa_y_proyeccion() {
        let m = Mat4::translate(30., 40., 5.)
            .mul(&Mat4::rot_z(33.))
            .mul(&Mat4::rot_y(20.))
            .mul(&Mat4::scale(2., 3., 1.));
        let i = m.mul(&m.inverse().unwrap());
        for k in 0..16 {
            assert!((i.0[k] - Mat4::IDENTITY.0[k]).abs() < 1e-9);
        }
        let p = m.project(7., -3.).unwrap();
        let q = m.unproject(p[0], p[1]).unwrap();
        assert!((q[0] - 7.).abs() < 1e-9 && (q[1] + 3.).abs() < 1e-9);
    }
}
