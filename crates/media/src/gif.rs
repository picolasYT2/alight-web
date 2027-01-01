//! Codificación GIF89a por fotogramas independientes.
//!
//! Cada fotograma lleva su propia paleta y no depende de los demás, así que
//! varios trabajadores pueden codificar en paralelo y el archivo final es la
//! concatenación de [`header`], los fotogramas en orden y [`trailer`].
//!
//! La paleta se obtiene con cortes que minimizan la varianza sobre un histograma
//! de 5 bits por canal (estadísticos acumulados en tres dimensiones), seguida de
//! un ajuste de centroides. Si la imagen tiene pocos colores se conservan exactos.

#[derive(Debug, Clone, Copy)]
pub struct GifFrameOpts {
    pub width: u16,
    pub height: u16,
    /// Duración en centésimas de segundo. Los navegadores ralentizan las < 2.
    pub delay_cs: u16,
    /// Difusión de error de Floyd–Steinberg.
    pub dither: bool,
    /// Los píxeles con alfa < 128 quedan transparentes. Si es `false`, el alfa
    /// se compone sobre negro.
    pub transparent: bool,
}

type Rgb = [u8; 3];

/// Cabecera del archivo. `loop_count` 0 repite indefinidamente.
pub fn header(width: u16, height: u16, loop_count: u16) -> Vec<u8> {
    let mut o = b"GIF89a".to_vec();
    o.extend_from_slice(&width.to_le_bytes());
    o.extend_from_slice(&height.to_le_bytes());
    o.extend_from_slice(&[0x70, 0, 0]); // sin paleta global
    o.extend_from_slice(b"\x21\xff\x0bNETSCAPE2.0\x03\x01");
    o.extend_from_slice(&loop_count.to_le_bytes());
    o.push(0);
    o
}

pub fn trailer() -> Vec<u8> {
    vec![0x3b]
}

/// Codifica un fotograma completo. Si faltan datos se completa con
/// transparente; con un tamaño nulo el resultado es un vector vacío.
pub fn encode_frame(rgba: &[u8], o: &GifFrameOpts) -> Vec<u8> {
    let (w, h) = (usize::from(o.width), usize::from(o.height));
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let mut pixels: Vec<Option<Rgb>> = Vec::with_capacity(w * h);
    pixels.extend(rgba.as_chunks::<4>().0.iter().take(w * h).map(|p| match (o.transparent, p[3]) {
        (_, 255) | (true, 128..) => Some([p[0], p[1], p[2]]),
        (true, _) => None,
        (false, a) => Some([p[0], p[1], p[2]].map(|c| ((u16::from(c) * u16::from(a) + 127) / 255) as u8)),
    }));
    pixels.resize(w * h, if o.transparent { None } else { Some([0; 3]) });

    let has_clear = pixels.iter().any(|p| p.is_none());
    let max = if has_clear { 255 } else { 256 };
    let (mut palette, indices) = match exact(&pixels, max) {
        Some(r) => r,
        None => {
            let palette = quantize(&pixels, max);
            let idx = if o.dither { dithered(&pixels, w, &palette) } else { plain(&pixels, &palette) };
            (palette, idx)
        }
    };
    // El color transparente ocupa la posición que sigue al último usado.
    let clear = palette.len();
    if has_clear {
        palette.push([0; 3]);
    }
    let bits = (1..8).find(|&b| palette.len() <= 1 << b).unwrap_or(8u8);
    palette.resize(1 << bits, [0; 3]);

    let mut out = Vec::with_capacity(w * h / 2 + 800);
    // Sin transparencia el fotograma siguiente tapa este por completo.
    let disposal = if o.transparent { 2 << 2 } else { 1 << 2 };
    out.extend_from_slice(&[0x21, 0xf9, 4, disposal | u8::from(has_clear)]);
    out.extend_from_slice(&o.delay_cs.to_le_bytes());
    out.extend_from_slice(&[if has_clear { clear as u8 } else { 0 }, 0]);
    out.extend_from_slice(&[0x2c, 0, 0, 0, 0]);
    out.extend_from_slice(&o.width.to_le_bytes());
    out.extend_from_slice(&o.height.to_le_bytes());
    out.push(0x80 | (bits - 1));
    out.extend_from_slice(palette.as_flattened());
    lzw(&indices, bits.max(2), &mut out);
    out
}

// ---------------------------------------------------------------------------
// Paleta

/// Paleta sin pérdidas cuando hay como mucho `max` colores distintos. El índice
/// de los píxeles transparentes es la longitud de la paleta; solo los hay si
/// `max` es 255, así que siempre cabe en un byte.
fn exact(pixels: &[Option<Rgb>], max: usize) -> Option<(Vec<Rgb>, Vec<u8>)> {
    const SLOTS: usize = 1024;
    let mut table: Vec<(u32, u8)> = vec![(u32::MAX, 0); SLOTS];
    let mut palette: Vec<Rgb> = Vec::new();
    let mut out = Vec::with_capacity(pixels.len());
    let mut clear_at = Vec::new();
    for (i, p) in pixels.iter().enumerate() {
        let Some(c) = p else {
            clear_at.push(i);
            out.push(0);
            continue;
        };
        let key = u32::from_le_bytes([c[0], c[1], c[2], 0]);
        let mut slot = (key.wrapping_mul(0x9E37_79B1) >> 22) as usize;
        loop {
            let (k, v) = table[slot];
            if k == key {
                out.push(v);
                break;
            }
            if k == u32::MAX {
                if palette.len() == max {
                    return None;
                }
                let v = palette.len() as u8;
                table[slot] = (key, v);
                palette.push(*c);
                out.push(v);
                break;
            }
            slot = (slot + 1) % SLOTS;
        }
    }
    for i in clear_at {
        out[i] = palette.len() as u8;
    }
    Some((palette, out))
}

/// Estadísticos de un conjunto de píxeles: número, sumas por canal y suma de
/// cuadrados. Caben en 64 bits incluso para 65535×65535 píxeles.
#[derive(Clone, Copy, Default)]
struct Stat {
    n: i64,
    sum: [i64; 3],
    sq: i64,
}

impl Stat {
    fn add(&mut self, o: &Stat) {
        self.n += o.n;
        self.sq += o.sq;
        for c in 0..3 {
            self.sum[c] += o.sum[c];
        }
    }
    fn sub(mut self, o: &Stat) -> Stat {
        self.n -= o.n;
        self.sq -= o.sq;
        for c in 0..3 {
            self.sum[c] -= o.sum[c];
        }
        self
    }
    /// |suma|² / n: cuanto mayor, menor es el error cuadrático del grupo.
    fn energy(&self) -> f64 {
        if self.n == 0 {
            return 0.0;
        }
        self.sum.iter().map(|&s| s as f64 * s as f64).sum::<f64>() / self.n as f64
    }
    fn error(&self) -> f64 {
        self.sq as f64 - self.energy()
    }
    fn mean(&self) -> Rgb {
        let n = self.n.max(1);
        self.sum.map(|s| ((s + n / 2) / n).clamp(0, 255) as u8)
    }
}

const SIDE: usize = 33;

fn cell(r: usize, g: usize, b: usize) -> usize {
    (r * SIDE + g) * SIDE + b
}

/// Caja del espacio de color: límites inferiores exclusivos, superiores inclusivos.
#[derive(Clone, Copy)]
struct Cube {
    lo: [usize; 3],
    hi: [usize; 3],
    error: f64,
}

/// Suma de una caja por inclusión-exclusión sobre la tabla acumulada.
fn volume(acc: &[Stat], lo: [usize; 3], hi: [usize; 3]) -> Stat {
    let at = |r, g, b| &acc[cell(r, g, b)];
    let face = |r: usize| {
        let mut s = at(r, hi[1], hi[2]).sub(at(r, lo[1], hi[2])).sub(at(r, hi[1], lo[2]));
        s.add(at(r, lo[1], lo[2]));
        s
    };
    face(hi[0]).sub(&face(lo[0]))
}

fn quantize(pixels: &[Option<Rgb>], max: usize) -> Vec<Rgb> {
    // Celda 0 de cada eje reservada para que los acumulados no tengan bordes.
    let mut hist = vec![Stat::default(); SIDE * SIDE * SIDE];
    for c in pixels.iter().flatten() {
        let v = c.map(usize::from);
        let s = &mut hist[cell((v[0] >> 3) + 1, (v[1] >> 3) + 1, (v[2] >> 3) + 1)];
        s.n += 1;
        for k in 0..3 {
            s.sum[k] += v[k] as i64;
            s.sq += (v[k] * v[k]) as i64;
        }
    }
    let points: Vec<Stat> = hist.iter().filter(|s| s.n > 0).copied().collect();
    // Acumulado en los tres ejes, in situ.
    let mut acc = hist;
    for step in [1, SIDE, SIDE * SIDE] {
        for i in 0..acc.len() {
            if i / step % SIDE > 0 {
                let p = acc[i - step];
                acc[i].add(&p);
            }
        }
    }

    let make = |lo, hi| Cube { lo, hi, error: volume(&acc, lo, hi).error() };
    let mut cubes = vec![make([0; 3], [SIDE - 1; 3])];
    while cubes.len() < max {
        // Divide la caja que más error aporta; si es indivisible se descarta.
        let Some((i, worst)) = cubes
            .iter()
            .enumerate()
            .filter(|(_, c)| c.error > 0.5)
            .max_by(|a, b| a.1.error.total_cmp(&b.1.error))
            .map(|(i, c)| (i, *c))
        else {
            break;
        };
        match best_cut(&acc, &worst) {
            Some((axis, at)) => {
                let (mut hi, mut lo) = (worst.hi, worst.lo);
                hi[axis] = at;
                lo[axis] = at;
                cubes[i] = make(worst.lo, hi);
                cubes.push(make(lo, worst.hi));
            }
            None => cubes[i].error = 0.0,
        }
    }
    let palette = cubes.iter().map(|c| volume(&acc, c.lo, c.hi).mean()).collect();
    refine(&points, palette)
}

/// Plano de corte que minimiza el error total de las dos mitades.
fn best_cut(acc: &[Stat], c: &Cube) -> Option<(usize, usize)> {
    let whole = volume(acc, c.lo, c.hi);
    let mut best = None;
    let mut top = 0.0;
    for axis in 0..3 {
        for at in c.lo[axis] + 1..c.hi[axis] {
            let mut hi = c.hi;
            hi[axis] = at;
            let a = volume(acc, c.lo, hi);
            let b = whole.sub(&a);
            if a.n == 0 || b.n == 0 {
                continue;
            }
            let e = a.energy() + b.energy();
            if e > top {
                top = e;
                best = Some((axis, at));
            }
        }
    }
    best
}

/// Una pasada de k-medias sobre las celdas ocupadas del histograma.
fn refine(points: &[Stat], palette: Vec<Rgb>) -> Vec<Rgb> {
    let near = Nearest::new(&palette);
    let mut groups = vec![Stat::default(); palette.len()];
    for p in points {
        groups[usize::from(near.find(p.mean()))].add(p);
    }
    let moved = |(g, old): (&Stat, Rgb)| if g.n > 0 { g.mean() } else { old };
    groups.iter().zip(palette).map(moved).collect()
}

/// Búsqueda del color más próximo, podada por la diferencia en verde.
struct Nearest {
    sorted: Vec<(Rgb, u8)>,
    /// Primera posición cuyo verde es >= que el índice.
    start: [u16; 256],
}

impl Nearest {
    fn new(palette: &[Rgb]) -> Self {
        let mut sorted: Vec<(Rgb, u8)> = palette.iter().take(256).enumerate().map(|(i, &c)| (c, i as u8)).collect();
        sorted.sort_by_key(|(c, _)| c[1]);
        let start = std::array::from_fn(|g| sorted.partition_point(|(c, _)| usize::from(c[1]) < g) as u16);
        Nearest { sorted, start }
    }

    fn find(&self, c: Rgb) -> u8 {
        let [r, g, b] = c.map(i32::from);
        let (mut best, mut min) = (0, i32::MAX);
        let mut visit = |&(p, i): &(Rgb, u8)| {
            let dg = (i32::from(p[1]) - g).pow(2);
            if dg >= min {
                return false;
            }
            let d = dg + (i32::from(p[0]) - r).pow(2) + (i32::from(p[2]) - b).pow(2);
            if d < min {
                (best, min) = (i, d);
            }
            true
        };
        let mid = usize::from(self.start[g as usize]);
        // Alterna hacia ambos lados hasta que el verde por sí solo ya es peor.
        let (mut up, mut down) = (self.sorted[mid..].iter(), self.sorted[..mid].iter().rev());
        let (mut go_up, mut go_down) = (true, true);
        while go_up || go_down {
            go_up = go_up && up.next().is_some_and(&mut visit);
            go_down = go_down && down.next().is_some_and(&mut visit);
        }
        best
    }
}

/// Memoria del color más próximo con 6 bits por canal.
struct Cache {
    near: Nearest,
    table: Vec<u16>,
}

impl Cache {
    fn new(palette: &[Rgb]) -> Self {
        Cache { near: Nearest::new(palette), table: vec![u16::MAX; 1 << 18] }
    }
    fn get(&mut self, c: Rgb) -> u8 {
        let [r, g, b] = c.map(|v| usize::from(v >> 2));
        let slot = &mut self.table[r << 12 | g << 6 | b];
        if *slot == u16::MAX {
            // Se representa la celda por su centro para no depender del orden.
            *slot = u16::from(self.near.find(c.map(|v| v & !3 | 2)));
        }
        *slot as u8
    }
}

fn plain(pixels: &[Option<Rgb>], palette: &[Rgb]) -> Vec<u8> {
    let mut cache = Cache::new(palette);
    let clear = palette.len() as u8;
    pixels.iter().map(|p| p.map_or(clear, |c| cache.get(c))).collect()
}

/// Floyd–Steinberg en zigzag. El error se guarda en dieciseisavos.
fn dithered(pixels: &[Option<Rgb>], w: usize, palette: &[Rgb]) -> Vec<u8> {
    let mut cache = Cache::new(palette);
    let clear = palette.len() as u8;
    let mut out = vec![0u8; pixels.len()];
    // Un margen a cada lado evita comprobar los bordes.
    let mut cur = vec![[0i32; 3]; w + 2];
    let mut next = cur.clone();
    for (y, (row, dst)) in pixels.chunks(w).zip(out.chunks_mut(w)).enumerate() {
        let reverse = y % 2 == 1;
        for k in 0..row.len() {
            let x = if reverse { row.len() - 1 - k } else { k };
            let Some(c) = row[x] else {
                dst[x] = clear;
                continue;
            };
            let e = cur[x + 1];
            let want: [i32; 3] = std::array::from_fn(|i| (i32::from(c[i]) + ((e[i] + 8) >> 4)).clamp(0, 255));
            let idx = cache.get(want.map(|v| v as u8));
            dst[x] = idx;
            let got = palette.get(usize::from(idx)).copied().unwrap_or_default();
            let (ahead, behind) = if reverse { (x, x + 2) } else { (x + 2, x) };
            for i in 0..3 {
                let d = want[i] - i32::from(got[i]);
                cur[ahead][i] += d * 7;
                next[behind][i] += d * 3;
                next[x + 1][i] += d * 5;
                next[ahead][i] += d;
            }
        }
        std::mem::swap(&mut cur, &mut next);
        next.fill([0; 3]);
    }
    out
}

// ---------------------------------------------------------------------------
// LZW

/// Agrupa códigos de longitud variable en subbloques de hasta 255 bytes.
struct BitSink<'a> {
    out: &'a mut Vec<u8>,
    acc: u32,
    bits: u32,
    block: usize,
}

impl BitSink<'_> {
    fn put(&mut self, code: u32, len: u32) {
        self.acc |= code << self.bits;
        self.bits += len;
        while self.bits >= 8 {
            self.byte(self.acc as u8);
            self.acc >>= 8;
            self.bits -= 8;
        }
    }
    fn byte(&mut self, b: u8) {
        if self.out.len() - self.block == 256 {
            self.out[self.block] = 255;
            self.block = self.out.len();
            self.out.push(0);
        }
        self.out.push(b);
    }
    fn finish(mut self) {
        if self.bits > 0 {
            self.byte(self.acc as u8);
        }
        let n = self.out.len() - self.block - 1;
        self.out[self.block] = n as u8;
        if n > 0 {
            self.out.push(0);
        }
    }
}

fn lzw(data: &[u8], min_bits: u8, out: &mut Vec<u8>) {
    const SLOTS: usize = 1 << 13;
    const EMPTY: u32 = u32::MAX;
    out.push(min_bits);
    let block = out.len();
    out.push(0);
    let mut sink = BitSink { out, acc: 0, bits: 0, block };
    let clear = 1u32 << min_bits;
    // Diccionario por dispersión: (prefijo, símbolo) → código.
    let mut table = vec![(EMPTY, 0u16); SLOTS];
    let mut len = u32::from(min_bits) + 1;
    let mut next = clear + 2;
    sink.put(clear, len);
    let Some((&first, rest)) = data.split_first() else {
        sink.put(clear + 1, len);
        return sink.finish();
    };
    let mut prefix = u32::from(first);
    for &s in rest {
        let key = prefix << 8 | u32::from(s);
        let mut slot = (key.wrapping_mul(0x9E37_79B1) >> 19) as usize;
        let found = loop {
            let (k, v) = table[slot];
            if k == key {
                break Some(v);
            }
            if k == EMPTY {
                break None;
            }
            slot = (slot + 1) % SLOTS;
        };
        if let Some(v) = found {
            prefix = u32::from(v);
            continue;
        }
        sink.put(prefix, len);
        if next < 4096 {
            table[slot] = (key, next as u16);
            // El decodificador va una entrada por detrás: el ancho crece cuando
            // el código recién creado ya no cabe.
            if next == 1 << len {
                len += 1;
            }
            next += 1;
        } else {
            sink.put(clear, len);
            table.fill((EMPTY, 0));
            len = u32::from(min_bits) + 1;
            next = clear + 2;
        }
        prefix = u32::from(s);
    }
    sink.put(prefix, len);
    // Ese último código también hace avanzar al decodificador.
    if next == 1 << len && len < 12 {
        len += 1;
    }
    sink.put(clear + 1, len);
    sink.finish();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Decodificador de referencia para un único fotograma.
    fn decode(f: &[u8]) -> (Vec<Option<Rgb>>, u8) {
        assert_eq!(f[..3], [0x21, 0xf9, 4]);
        let clear_idx = (f[3] & 1 == 1).then_some(f[6]);
        assert_eq!(f[8], 0x2c);
        let n = 2usize << (f[17] & 7);
        let pal = &f[18..18 + n * 3];
        let mut at = 18 + n * 3;
        let min = u32::from(f[at]);
        at += 1;
        let mut data: Vec<u8> = Vec::new();
        while f[at] != 0 {
            let l = f[at] as usize;
            data.extend(&f[at + 1..at + 1 + l]);
            at += l + 1;
        }
        assert_eq!(at + 1, f.len());
        let clear = 1usize << min;
        let (mut pos, mut len) = (0usize, min + 1);
        let mut dict: Vec<Vec<u8>> = Vec::new();
        let mut out: Vec<u8> = Vec::new();
        let mut prev: Option<Vec<u8>> = None;
        loop {
            let code: usize = (0..len as usize).map(|i| usize::from(data[(pos + i) / 8] >> ((pos + i) % 8) & 1) << i).sum();
            pos += len as usize;
            if code == clear {
                dict = (0..clear + 2).map(|i| vec![i as u8]).collect();
                len = min + 1;
                prev = None;
                continue;
            }
            if code == clear + 1 {
                break;
            }
            let entry = match (&prev, dict.get(code)) {
                (_, Some(e)) => e.clone(),
                (Some(p), None) => [&p[..], &p[..1]].concat(),
                _ => panic!("código no válido"),
            };
            if let Some(p) = prev {
                if dict.len() < 4096 {
                    dict.push([&p[..], &entry[..1]].concat());
                }
            }
            if dict.len() == 1 << len && len < 12 {
                len += 1;
            }
            out.extend(&entry);
            prev = Some(entry);
        }
        let px = out.iter().map(|&i| (Some(i) != clear_idx).then(|| [0, 1, 2].map(|c| pal[i as usize * 3 + c]))).collect();
        (px, f[3] >> 2 & 7)
    }

    fn opts(width: u16, height: u16, dither: bool, transparent: bool) -> GifFrameOpts {
        GifFrameOpts { width, height, delay_cs: 4, dither, transparent }
    }

    fn gradient(w: usize, h: usize) -> Vec<u8> {
        (0..w * h).flat_map(|i| {
            let (x, y) = (i % w, i / w);
            [(x * 255 / w) as u8, (y * 255 / h) as u8, ((x + y) * 255 / (w + h)) as u8, 255]
        }).collect()
    }

    fn mse(a: &[u8], b: &[Option<Rgb>]) -> f64 {
        let s: i64 = a.chunks(4).zip(b).flat_map(|(a, b)| (0..3).map(move |c| (a[c] as i64 - b.unwrap()[c] as i64).pow(2))).sum();
        s as f64 / (b.len() * 3) as f64
    }

    #[test]
    fn pocos_colores_sin_perdida() {
        for colors in [1usize, 2, 3, 5, 17, 255, 256] {
            let img: Vec<u8> = (0..97 * 61).flat_map(|i| {
                let k = (i * i / 7 + i / 13) % colors;
                [k as u8, (k * 7) as u8, 200, 255]
            }).collect();
            let (px, disposal) = decode(&encode_frame(&img, &opts(97, 61, true, false)));
            assert_eq!(mse(&img, &px), 0.0);
            assert_eq!(disposal, 1);
        }
    }

    #[test]
    fn calidad_en_degradados() {
        let img = gradient(320, 200);
        let (px, _) = decode(&encode_frame(&img, &opts(320, 200, false, false)));
        assert!(mse(&img, &px) < 40.0, "mse {}", mse(&img, &px));
        let (px, _) = decode(&encode_frame(&img, &opts(320, 200, true, false)));
        assert!(mse(&img, &px) < 80.0, "mse {}", mse(&img, &px));
        // Con difusión, el promedio por zonas debe aproximarse al original.
        for by in 0..25 {
            for bx in 0..40 {
                for c in 0..3 {
                    let (mut a, mut b) = (0i32, 0i32);
                    for i in 0..64 {
                        let at = (by * 8 + i / 8) * 320 + bx * 8 + i % 8;
                        a += i32::from(img[at * 4 + c]);
                        b += i32::from(px[at].unwrap()[c]);
                    }
                    assert!((a - b).abs() < 64 * 12, "zona {bx},{by}: {}", (a - b) / 64);
                }
            }
        }
    }

    #[test]
    fn transparencia() {
        for many in [false, true] {
            let mut img = if many { gradient(200, 200) } else { [1, 2, 3, 255].repeat(40000) };
            for i in (0..40000).step_by(3) {
                img[i * 4 + 3] = 127;
            }
            for dither in [false, true] {
                let (px, disposal) = decode(&encode_frame(&img, &opts(200, 200, dither, true)));
                assert!(px.iter().enumerate().all(|(i, p)| p.is_none() == (i % 3 == 0)));
                assert_eq!(disposal, 2);
            }
        }
        // Sin transparencia se compone sobre negro.
        let (px, _) = decode(&encode_frame(&[200, 100, 50, 128], &opts(1, 1, false, false)));
        assert_eq!(px, [Some([100, 50, 25])]);
    }

    #[test]
    fn ruido_y_entradas_incompletas() {
        // El ruido obliga a vaciar el diccionario muchas veces.
        let mut s = 1u32;
        let img: Vec<u8> = (0..300 * 300 * 4).map(|_| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            (s >> 24) as u8 | 128
        }).collect();
        let (px, _) = decode(&encode_frame(&img, &opts(300, 300, true, true)));
        assert_eq!(px.len(), 90000);
        // Longitudes sucesivas para cubrir cada cambio de ancho de código.
        for n in 1..1500u16 {
            let (px, _) = decode(&encode_frame(&img, &opts(n, 1, false, false)));
            assert_eq!(px.len(), n as usize);
        }
        assert!(encode_frame(&[], &opts(0, 5, false, false)).is_empty());
        assert_eq!(decode(&encode_frame(&[], &opts(2, 2, true, true))).0, [None; 4]);
        assert_eq!(decode(&encode_frame(&[], &opts(2, 2, true, false))).0, [Some([0; 3]); 4]);
    }

    #[test]
    fn vecino_mas_proximo() {
        let pal: Vec<Rgb> = (0..200u32).map(|i| [(i * 37) as u8, (i * 91) as u8, (i * 53) as u8]).collect();
        let near = Nearest::new(&pal);
        let d = |a: Rgb, b: Rgb| (0..3).map(|i| (a[i] as i32 - b[i] as i32).pow(2)).sum::<i32>();
        for i in 0..5000u32 {
            let c = [(i * 7) as u8, (i * 13) as u8, (i * 29) as u8];
            let want = pal.iter().map(|&p| d(p, c)).min().unwrap();
            assert_eq!(d(pal[near.find(c) as usize], c), want);
        }
    }
}
