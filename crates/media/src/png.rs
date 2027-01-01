//! Codificador PNG de 8 bits RGBA con filtrado adaptativo por fila.

use crate::crc::crc32;
use miniz_oxide::deflate::core::{create_comp_flags_from_zip_params, CompressorOxide};
use miniz_oxide::deflate::stream::deflate;
use miniz_oxide::{MZFlush, MZStatus};

/// Tamaño de cada fragmento IDAT.
const IDAT: usize = 1 << 16;

fn chunk(o: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    o.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let at = o.len();
    o.extend_from_slice(kind);
    o.extend_from_slice(data);
    let crc = crc32(0, &o[at..]);
    o.extend_from_slice(&crc.to_be_bytes());
}

/// Codifica una imagen RGBA sin premultiplicar. `level` va de 0 (sin compresión)
/// a 10. Si faltan datos se completa con transparente; con un tamaño nulo el
/// resultado es un vector vacío, porque PNG no admite imágenes sin píxeles.
pub fn encode_rgba(rgba: &[u8], width: u32, height: u32, level: u8) -> Vec<u8> {
    let Some(stride) = (width as usize).checked_mul(4) else { return Vec::new() };
    if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32 {
        return Vec::new();
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"sRGB", &[0]);

    let flags = create_comp_flags_from_zip_params(i32::from(level.min(10)), 15, 0);
    let mut comp = Box::new(CompressorOxide::new(flags));
    let mut buf = vec![0u8; IDAT];
    let mut used = 0;
    // Entrega bytes al compresor y emite un IDAT cada vez que se llena el búfer.
    let mut feed = |mut input: &[u8], last: bool, out: &mut Vec<u8>| loop {
        let flush = if last { MZFlush::Finish } else { MZFlush::None };
        let r = deflate(&mut comp, input, &mut buf[used..], flush);
        input = &input[r.bytes_consumed.min(input.len())..];
        used += r.bytes_written;
        let end = matches!(r.status, Ok(MZStatus::StreamEnd));
        if used == IDAT || end {
            chunk(out, b"IDAT", &buf[..used]);
            used = 0;
        } else if r.bytes_written == 0 && r.bytes_consumed == 0 || r.status.is_err() {
            break;
        }
        if end || (input.is_empty() && !last) {
            break;
        }
    };

    let blank = vec![0u8; stride];
    let mut padded = Vec::new();
    let mut prev: &[u8] = &blank;
    let mut rows: [Vec<u8>; 5] = std::array::from_fn(|f| {
        let mut v = vec![0; stride + 1];
        v[0] = f as u8;
        v
    });
    // Las filas incompletas solo pueden estar al final de la entrada.
    let full = (rgba.len() / stride).min(height as usize);
    if full < height as usize && !rgba.len().is_multiple_of(stride) {
        padded = rgba[full * stride..].to_vec();
        padded.resize(stride, 0);
    }
    for y in 0..height as usize {
        let cur: &[u8] = if y < full {
            &rgba[y * stride..][..stride]
        } else if y == full && !padded.is_empty() {
            &padded
        } else {
            &blank
        };
        let best = if level == 0 {
            rows[0][1..].copy_from_slice(cur);
            0
        } else {
            filter_row(cur, prev, &mut rows)
        };
        feed(&rows[best], false, &mut out);
        prev = cur;
    }
    feed(&[], true, &mut out);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// Calcula los cinco filtros y devuelve el de menor suma de valores absolutos.
fn filter_row(cur: &[u8], prev: &[u8], rows: &mut [Vec<u8>; 5]) -> usize {
    let n = cur.len();
    let prev = &prev[..n];
    let [none, sub, up, avg, paeth] = rows;
    none[1..].copy_from_slice(cur);
    let (sub, up) = (&mut sub[1..=n], &mut up[1..=n]);
    let (avg, paeth) = (&mut avg[1..=n], &mut paeth[1..=n]);
    for i in 0..n.min(4) {
        sub[i] = cur[i];
        avg[i] = cur[i].wrapping_sub(prev[i] / 2);
        paeth[i] = cur[i].wrapping_sub(prev[i]);
    }
    for ((o, &c), &b) in up.iter_mut().zip(cur).zip(prev) {
        *o = c.wrapping_sub(b);
    }
    // Ventanas de igual longitud para que el compilador vectorice.
    let (a, c, x, b) = (&cur[..n - 4], &prev[..n - 4], &cur[4..], &prev[4..]);
    for ((o, &x), &a) in sub[4..].iter_mut().zip(x).zip(a) {
        *o = x.wrapping_sub(a);
    }
    for (((o, &x), &a), &b) in avg[4..].iter_mut().zip(x).zip(a).zip(b) {
        *o = x.wrapping_sub(((u16::from(a) + u16::from(b)) / 2) as u8);
    }
    for ((((o, &x), &a), &b), &c) in paeth[4..].iter_mut().zip(x).zip(a).zip(b).zip(c) {
        let (ia, ib, ic) = (i16::from(a), i16::from(b), i16::from(c));
        let (pa, pb, pc) = ((ib - ic).abs(), (ia - ic).abs(), (ia + ib - 2 * ic).abs());
        let up_or_diag = if pb <= pc { b } else { c };
        *o = x.wrapping_sub(if pa <= pb && pa <= pc { a } else { up_or_diag });
    }
    let (mut best, mut min) = (0, u64::MAX);
    for (i, r) in rows.iter().enumerate() {
        let cost: u64 = r[1..]
            .chunks(1 << 16)
            .map(|c| u64::from(c.iter().map(|&v| u32::from((v as i8).unsigned_abs())).sum::<u32>()))
            .sum();
        if cost < min {
            (best, min) = (i, cost);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytes::be32;

    /// Decodificador mínimo para comprobar la ida y vuelta.
    fn decode(png: &[u8]) -> Vec<u8> {
        let (mut at, mut z, mut w) = (8, Vec::new(), 0);
        while at < png.len() {
            let n = be32(png, at).unwrap() as usize;
            let body = &png[at + 4..at + 8 + n];
            assert_eq!(be32(png, at + 8 + n), Some(crc32(0, body)));
            match &body[..4] {
                b"IHDR" => w = be32(body, 4).unwrap() as usize * 4,
                b"IDAT" => z.extend(&body[4..]),
                _ => {}
            }
            at += n + 12;
        }
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&z).unwrap();
        let mut out: Vec<u8> = Vec::new();
        for r in raw.chunks(w + 1) {
            let base = out.len();
            for i in 0..w {
                let a = if i >= 4 { out[base + i - 4] } else { 0 } as i32;
                let b = if base > 0 { out[base + i - w] } else { 0 } as i32;
                let c = if i >= 4 && base > 0 { out[base + i - w - 4] } else { 0 } as i32;
                let p = a + b - c;
                let pred = match r[0] {
                    0 => 0,
                    1 => a,
                    2 => b,
                    3 => (a + b) / 2,
                    _ => *[a, b, c].iter().min_by_key(|v| (p - **v).abs()).unwrap(),
                };
                out.push(r[i + 1].wrapping_add(pred as u8));
            }
        }
        out
    }

    #[test]
    fn ida_y_vuelta() {
        for (w, h) in [(1u32, 1u32), (3, 5), (257, 130), (700, 90)] {
            let img: Vec<u8> = (0..w * h * 4)
                .map(|i| match i / 4 % w / 40 % 3 {
                    0 => (i / 7) as u8,
                    1 => (i.wrapping_mul(2654435761) >> 13) as u8,
                    _ => (i / 4 / w) as u8,
                })
                .collect();
            for level in [0, 1, 6, 10, 255] {
                assert!(decode(&encode_rgba(&img, w, h, level)) == img, "{w}x{h} nivel {level}");
            }
        }
    }

    #[test]
    fn entradas_incompletas() {
        assert!(encode_rgba(&[], 0, 4, 6).is_empty());
        assert_eq!(decode(&encode_rgba(&[], 2, 2, 6)), [0; 16]);
        let d = decode(&encode_rgba(&[7; 11], 2, 2, 6));
        assert_eq!(d, [&[7u8; 11][..], &[0; 5]].concat());
    }
}
