//! WAV con PCM de 16 bits.

/// Codifica canales planos en [-1, 1]. Los canales más cortos se completan con
/// silencio y los valores fuera de rango se recortan.
pub fn encode_pcm16(channels: &[&[f32]], sample_rate: u32) -> Vec<u8> {
    let channels = &channels[..channels.len().min(0x7fff)];
    let align = channels.len().max(1) * 2;
    // RIFF usa tamaños de 32 bits: se recorta lo que no cabe.
    let limit = (u32::MAX as usize - 44) / align;
    let frames = channels.iter().map(|c| c.len()).max().unwrap_or(0).min(limit);
    let bytes = frames * align;

    let mut o = Vec::with_capacity(44 + bytes);
    o.extend_from_slice(b"RIFF");
    o.extend_from_slice(&(bytes as u32 + 36).to_le_bytes());
    o.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0");
    o.extend_from_slice(&((align / 2) as u16).to_le_bytes());
    o.extend_from_slice(&sample_rate.to_le_bytes());
    o.extend_from_slice(&sample_rate.saturating_mul(align as u32).to_le_bytes());
    o.extend_from_slice(&(align as u16).to_le_bytes());
    o.extend_from_slice(b"\x10\0data");
    o.extend_from_slice(&(bytes as u32).to_le_bytes());
    for i in 0..frames {
        for c in channels {
            // La conversión satura y transforma NaN en 0.
            let v = (c.get(i).copied().unwrap_or(0.0).clamp(-1.0, 1.0) * 32767.0).round() as i16;
            o.extend_from_slice(&v.to_le_bytes());
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cabecera_y_muestras() {
        let w = encode_pcm16(&[&[0.0, 1.0, -2.0], &[f32::NAN, 0.5]], 48000);
        assert_eq!(w.len(), 44 + 12);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(w[4..8], 48u32.to_le_bytes());
        assert_eq!(w[22..24], [2, 0]);
        assert_eq!(w[28..32], 192_000u32.to_le_bytes());
        let s: Vec<i16> = w[44..].chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        assert_eq!(s, [0, 0, 32767, 16384, -32767, 0]);
        assert_eq!(encode_pcm16(&[], 8000).len(), 44);
    }
}
