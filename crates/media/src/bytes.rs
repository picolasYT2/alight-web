//! Lectura de enteros con comprobación de límites y recorrido de cajas ISO-BMFF.

/// Lee `N` bytes a partir de `off`, o `None` si no caben.
fn arr<const N: usize>(b: &[u8], off: usize) -> Option<[u8; N]> {
    b.get(off..off.checked_add(N)?)?.try_into().ok()
}

pub fn be16(b: &[u8], off: usize) -> Option<u16> {
    arr(b, off).map(u16::from_be_bytes)
}
pub fn be32(b: &[u8], off: usize) -> Option<u32> {
    arr(b, off).map(u32::from_be_bytes)
}
pub fn be64(b: &[u8], off: usize) -> Option<u64> {
    arr(b, off).map(u64::from_be_bytes)
}
pub fn le16(b: &[u8], off: usize) -> Option<u16> {
    arr(b, off).map(u16::from_le_bytes)
}
pub fn le32(b: &[u8], off: usize) -> Option<u32> {
    arr(b, off).map(u32::from_le_bytes)
}
pub fn le64(b: &[u8], off: usize) -> Option<u64> {
    arr(b, off).map(u64::from_le_bytes)
}

/// Iterador sobre las cajas contenidas en un bloque. Ante una caja corrupta se
/// detiene: quien llama detecta después la ausencia de las obligatorias.
pub struct Boxes<'a> {
    rest: &'a [u8],
}

pub fn boxes(data: &[u8]) -> Boxes<'_> {
    Boxes { rest: data }
}

impl<'a> Iterator for Boxes<'a> {
    type Item = ([u8; 4], &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let size32 = be32(self.rest, 0)?;
        let kind: [u8; 4] = arr(self.rest, 4)?;
        let (head, total) = match size32 {
            // En QuickTime un tamaño 0 con tipo nulo es un terminador de lista.
            0 if kind == [0; 4] => return None,
            0 => (8, self.rest.len()),
            1 => (16, usize::try_from(be64(self.rest, 8)?).ok()?),
            n => (8, n as usize),
        };
        if total < head || total > self.rest.len() {
            self.rest = &[];
            return None;
        }
        let payload = &self.rest[head..total];
        self.rest = &self.rest[total..];
        Some((kind, payload))
    }
}

/// Primera caja hija del tipo pedido.
pub fn find<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data).find(|(k, _)| k == kind).map(|(_, p)| p)
}

/// Lector de bits, del más significativo al menos.
pub struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Bits<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Bits { data, pos: 0 }
    }
    pub fn read(&mut self, n: u32) -> Option<u32> {
        let mut v = 0u32;
        for _ in 0..n {
            let byte = *self.data.get(self.pos / 8)?;
            v = (v << 1) | u32::from(byte >> (7 - self.pos % 8) & 1);
            self.pos += 1;
        }
        Some(v)
    }
}

/// Nombre legible de un código de cuatro caracteres.
pub fn fourcc(t: &[u8; 4]) -> String {
    t.iter()
        .map(|&c| if (0x20..0x7f).contains(&c) { c as char } else { '?' })
        .collect::<String>()
        .trim_end()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cajas_y_terminadores() {
        let mut d = vec![0, 0, 0, 10];
        d.extend(b"abcd\x01\x02");
        d.extend([0, 0, 0, 1]);
        d.extend(b"larg");
        d.extend(17u64.to_be_bytes());
        d.push(7);
        d.extend([0; 8]);
        d.extend([0, 0, 0, 8]);
        d.extend(b"nope");
        let v: Vec<_> = boxes(&d).collect();
        assert_eq!(v, vec![(*b"abcd", &[1u8, 2][..]), (*b"larg", &[7u8][..])]);
        assert_eq!(find(&d, b"larg"), Some(&[7u8][..]));
        // Caja que dice medir más de lo que hay.
        assert_eq!(boxes(&[0, 0, 1, 0, b'a', b'b', b'c', b'd']).count(), 0);
    }

    #[test]
    fn bits() {
        let mut b = Bits::new(&[0b1010_0000, 0xff]);
        assert_eq!(b.read(3), Some(5));
        assert_eq!(b.read(9), Some(0b0_0000_1111));
        assert_eq!(b.read(5), None);
    }
}
