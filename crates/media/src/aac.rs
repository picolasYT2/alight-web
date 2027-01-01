//! AudioSpecificConfig de AAC (ISO/IEC 14496-3): análisis y síntesis.

use crate::bytes::Bits;

const RATES: [u32; 13] = [
    96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350,
];

#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Asc {
    /// Tipo de objeto: 2 = LC, 5 = HE (SBR), 29 = HEv2 (PS).
    pub aot: u32,
    /// Frecuencia de salida, contando la extensión SBR.
    pub sample_rate: u32,
    /// 0 si el número de canales se describe dentro del flujo.
    pub channels: u32,
}

fn read_aot(b: &mut Bits) -> Option<u32> {
    match b.read(5)? {
        31 => Some(32 + b.read(6)?),
        n => Some(n),
    }
}

fn read_rate(b: &mut Bits) -> Option<u32> {
    match b.read(4)? {
        15 => b.read(24),
        i => RATES.get(i as usize).copied(),
    }
}

pub fn parse_asc(d: &[u8]) -> Option<Asc> {
    let mut b = Bits::new(d);
    let aot = read_aot(&mut b)?;
    let mut sample_rate = read_rate(&mut b)?;
    let cfg = b.read(4)?;
    let channels = match cfg {
        0..=6 => cfg,
        7 | 12 | 14 => 8,
        11 => 7,
        _ => 0,
    };
    if aot == 5 || aot == 29 {
        sample_rate = read_rate(&mut b)?;
        return Some(Asc { aot, sample_rate, channels });
    }
    // Señalización de SBR compatible hacia atrás, al final de la configuración.
    let sbr = (|| {
        if aot != 2 || cfg == 0 {
            return None;
        }
        b.read(1)?; // frameLengthFlag
        if b.read(1)? == 1 {
            b.read(14)?; // coreCoderDelay
        }
        b.read(1)?; // extensionFlag
        if b.read(11)? != 0x2b7 || b.read(5)? != 5 || b.read(1)? != 1 {
            return None;
        }
        read_rate(&mut b)
    })();
    Some(match sbr {
        Some(r) => Asc { aot: 5, sample_rate: r, channels },
        None => Asc { aot, sample_rate, channels },
    })
}

/// Construye una configuración mínima cuando el codificador no la aporta.
pub fn make_asc(aot: u32, sample_rate: u32, channels: u32) -> Vec<u8> {
    let mut acc: u128 = 0;
    let mut n = 0u32;
    let mut put = |v: u32, bits: u32| {
        acc = (acc << bits) | u128::from(v);
        n += bits;
    };
    let ch = match channels {
        8 => 7,
        c => c.min(6),
    };
    let sbr = aot == 5 || aot == 29;
    let base = if sbr { sample_rate / 2 } else { sample_rate };
    put(if aot == 0 || aot > 30 { 2 } else { aot }, 5);
    // Con frecuencias fuera de la tabla el valor explícito ocupa 24 bits.
    for (i, r) in [base, sample_rate].into_iter().enumerate() {
        if i == 1 && !sbr {
            break;
        }
        match RATES.iter().position(|&x| x == r) {
            Some(k) => put(k as u32, 4),
            None => {
                put(15, 4);
                put(r & 0xff_ffff, 24);
            }
        }
        if i == 0 {
            put(ch, 4);
        }
    }
    if sbr {
        put(2, 5);
    }
    put(0, 3);
    let pad = (8 - n % 8) % 8;
    acc <<= pad;
    let len = ((n + pad) / 8) as usize;
    acc.to_be_bytes()[16 - len.min(16)..].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lc_y_sbr() {
        // AAC-LC, 44,1 kHz, estéreo.
        assert_eq!(make_asc(2, 44100, 2), vec![0x12, 0x10]);
        assert_eq!(make_asc(2, 48000, 2), vec![0x11, 0x90]);
        for (aot, r, c) in [(2, 48000, 1), (2, 44100, 6), (5, 48000, 2), (2, 12345, 2), (29, 44100, 1)] {
            let a = parse_asc(&make_asc(aot, r, c)).unwrap();
            assert_eq!(a, Asc { aot, sample_rate: r, channels: c });
        }
        // LC a 24 kHz con extensión SBR explícita a 48 kHz.
        let a = parse_asc(&[0x13, 0x10, 0x56, 0xe5, 0x98]).unwrap();
        assert_eq!((a.aot, a.sample_rate, a.channels), (5, 48000, 2));
        assert_eq!(parse_asc(&[]), None);
        assert_eq!(parse_asc(&[0x12]), None);
    }
}
