//! ZIP: escritura sin compresión y lectura de entradas almacenadas o deflate.

use crate::bytes::{le16, le32, le64};
use crate::crc::crc32;
use miniz_oxide::inflate::decompress_to_vec_with_limit;

/// Máximo total descomprimido por llamada a [`read`].
const READ_LIMIT: u64 = 2 << 30;
const MAX32: u64 = u32::MAX as u64;
/// Los bloques pequeños se agrupan hasta este tamaño.
const CHUNK_BYTES: usize = 4 << 20;
/// 1 de enero de 1980, la fecha mínima: el crate no tiene acceso al reloj y así
/// el resultado es reproducible.
const DATE: u16 = 0x21;

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
const END64: u32 = 0x0606_4b50;
const LOCATOR64: u32 = 0x0706_4b50;

/// Escritor de ZIP sin compresión, pensado para contenido ya comprimido.
#[derive(Debug, Default)]
pub struct ZipWriter {
    chunks: Vec<Vec<u8>>,
    central: Vec<u8>,
    offset: u64,
    count: u64,
}

fn put(o: &mut Vec<u8>, parts: &[&[u8]]) {
    parts.iter().for_each(|p| o.extend_from_slice(p));
}

impl ZipWriter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Añade un archivo. Las barras del nombre se normalizan a `/`.
    pub fn add(&mut self, name: &str, data: &[u8]) {
        let name = name.replace('\\', "/");
        let mut name = name.trim_start_matches('/');
        while name.len() > usize::from(u16::MAX) {
            name = &name[..name.len() - name.chars().next_back().map_or(1, char::len_utf8)];
        }
        let (size, at) = (data.len() as u64, self.offset);
        let crc = crc32(0, data).to_le_bytes();
        let big = size >= MAX32;
        let s32 = (size.min(MAX32) as u32).to_le_bytes();
        let version: u16 = if big || at >= MAX32 { 45 } else { 20 };

        let mut extra = Vec::new();
        if big {
            put(&mut extra, &[&size.to_le_bytes(), &size.to_le_bytes()]);
        }
        let local_extra = zip64_extra(&extra);
        if at >= MAX32 {
            put(&mut extra, &[&at.to_le_bytes()]);
        }
        let central_extra = zip64_extra(&extra);

        // Campos comunes: bandera UTF-8, método 0, fecha, CRC y tamaños.
        let mut common = Vec::with_capacity(26);
        put(&mut common, &[&version.to_le_bytes(), &[0, 8, 0, 0, 0, 0], &DATE.to_le_bytes(), &crc, &s32, &s32]);
        put(&mut common, &[&(name.len() as u16).to_le_bytes()]);

        let mut local = Vec::with_capacity(30 + name.len() + local_extra.len());
        put(&mut local, &[&LOCAL.to_le_bytes(), &common, &(local_extra.len() as u16).to_le_bytes()]);
        put(&mut local, &[name.as_bytes(), &local_extra]);

        let c = &mut self.central;
        put(c, &[&CENTRAL.to_le_bytes(), &version.to_le_bytes(), &common]);
        put(c, &[&(central_extra.len() as u16).to_le_bytes(), &[0; 10]]);
        put(c, &[&(at.min(MAX32) as u32).to_le_bytes(), name.as_bytes(), &central_extra]);

        self.push(&local);
        self.push(data);
        self.count += 1;
    }

    fn push(&mut self, data: &[u8]) {
        self.offset += data.len() as u64;
        match self.chunks.last_mut() {
            Some(c) if c.len() + data.len() <= CHUNK_BYTES => c.extend_from_slice(data),
            _ => self.chunks.push(data.to_vec()),
        }
    }

    /// Cierra el archivo. Los bloques devueltos se concatenan en orden.
    pub fn finish(mut self) -> Vec<Vec<u8>> {
        let mut tail = std::mem::take(&mut self.central);
        let (start, size, n) = (self.offset, tail.len() as u64, self.count);
        if n >= 0xffff || start >= MAX32 || size >= MAX32 {
            let end = start + size;
            put(&mut tail, &[&END64.to_le_bytes(), &44u64.to_le_bytes(), &[45, 0, 45, 0], &[0; 8]]);
            for v in [n, n, size, start] {
                put(&mut tail, &[&v.to_le_bytes()]);
            }
            put(&mut tail, &[&LOCATOR64.to_le_bytes(), &[0; 4], &end.to_le_bytes(), &[1, 0, 0, 0]]);
        }
        let n16 = (n.min(0xffff) as u16).to_le_bytes();
        put(&mut tail, &[&END.to_le_bytes(), &[0; 4], &n16, &n16]);
        put(&mut tail, &[&(size.min(MAX32) as u32).to_le_bytes(), &(start.min(MAX32) as u32).to_le_bytes(), &[0, 0]]);
        self.push(&tail);
        self.chunks
    }
}

fn zip64_extra(body: &[u8]) -> Vec<u8> {
    if body.is_empty() {
        return Vec::new();
    }
    [&[1, 0], &(body.len() as u16).to_le_bytes()[..], body].concat()
}

/// Lee todos los archivos de un ZIP. Los directorios se omiten y los nombres se
/// sanean para que no puedan salir de la carpeta de destino.
pub fn read(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    read_limited(bytes, READ_LIMIT)
}

struct Entry<'a> {
    name: String,
    data: &'a [u8],
    method: u16,
    size: usize,
    crc: u32,
}

fn read_limited(bytes: &[u8], limit: u64) -> Result<Vec<(String, Vec<u8>)>, String> {
    let entries = directory(bytes)?;
    // Se comprueba lo declarado antes de reservar memoria.
    let mut total = 0u64;
    for e in &entries {
        total = total.saturating_add(e.size as u64);
        if total > limit {
            return Err("el ZIP descomprimido supera el tamaño permitido".into());
        }
    }
    let mut out = Vec::with_capacity(entries.len());
    for e in entries {
        let data = match e.method {
            0 if e.data.len() == e.size => e.data.to_vec(),
            // El límite es el tamaño declarado: mentir en él no sirve de nada.
            8 => decompress_to_vec_with_limit(e.data, e.size)
                .map_err(|_| format!("datos comprimidos dañados en '{}'", e.name))?,
            0 => return Err(format!("tamaños incoherentes en '{}'", e.name)),
            m => return Err(format!("método de compresión {m} no soportado en '{}'", e.name)),
        };
        if data.len() != e.size || crc32(0, &data) != e.crc {
            return Err(format!("'{}' está dañado (CRC incorrecto)", e.name));
        }
        out.push((e.name, data));
    }
    Ok(out)
}

/// Interpreta el directorio central sin descomprimir nada.
fn directory(b: &[u8]) -> Result<Vec<Entry<'_>>, String> {
    let bad = || "directorio central del ZIP dañado".to_string();
    let usz = |v: u64| usize::try_from(v).map_err(|_| bad());
    // El registro final puede ir seguido de un comentario de hasta 64 KB.
    let end = (b.len().saturating_sub(22 + 0xffff)..=b.len().saturating_sub(22))
        .rev()
        .find(|&i| {
            le32(b, i) == Some(END) && le16(b, i + 20).is_some_and(|n| i + 22 + usize::from(n) <= b.len())
        })
        .ok_or("no es un archivo ZIP")?;
    let mut count = u64::from(le16(b, end + 10).ok_or_else(bad)?);
    let mut size = u64::from(le32(b, end + 12).ok_or_else(bad)?);
    let mut start = u64::from(le32(b, end + 16).ok_or_else(bad)?);
    let mut dir_end = end as u64;
    let locator = end.checked_sub(20).filter(|&l| le32(b, l) == Some(LOCATOR64));
    if let (Some(l), true) = (locator, count == 0xffff || size == MAX32 || start == MAX32) {
        // Con datos antepuestos la posición declarada no vale: se prueba también
        // la inmediatamente anterior al localizador.
        let declared = le64(b, l + 8).and_then(|v| usize::try_from(v).ok());
        let e = [declared, l.checked_sub(56)]
            .into_iter()
            .flatten()
            .find(|&e| le32(b, e) == Some(END64))
            .ok_or_else(bad)?;
        count = le64(b, e + 32).ok_or_else(bad)?;
        size = le64(b, e + 40).ok_or_else(bad)?;
        start = le64(b, e + 48).ok_or_else(bad)?;
        dir_end = e as u64;
    }
    // Bytes antepuestos al ZIP (por ejemplo, un autoextraíble).
    let shift = dir_end.checked_sub(size).and_then(|s| s.checked_sub(start)).ok_or_else(bad)?;

    let mut at = usz(start + shift)?;
    let mut out = Vec::new();
    for _ in 0..count {
        if le32(b, at) != Some(CENTRAL) {
            return Err(bad());
        }
        let h = b.get(at..).and_then(|h| h.get(..46)).ok_or_else(bad)?;
        let f16 = |o| le16(h, o).unwrap_or(0);
        let f32 = |o| u64::from(le32(h, o).unwrap_or(0));
        let (flags, method, crc) = (f16(8), f16(10), f32(16) as u32);
        let (mut packed, mut size, mut local) = (f32(20), f32(24), f32(42));
        let (n_name, n_extra, n_comment) = (usize::from(f16(28)), usize::from(f16(30)), usize::from(f16(32)));
        let rest = &b[at + 46..];
        let raw = rest.get(..n_name).ok_or_else(bad)?;
        let mut extra = rest.get(n_name..n_name + n_extra).ok_or_else(bad)?;
        at += 46 + n_name + n_extra + n_comment;

        while let (Some(id), Some(n)) = (le16(extra, 0), le16(extra, 2)) {
            let Some(body) = extra.get(4..4 + usize::from(n)) else { break };
            if id == 1 {
                // Solo aparecen los campos saturados, en este orden.
                let mut o = 0;
                for v in [&mut size, &mut packed, &mut local] {
                    if *v == MAX32 {
                        *v = le64(body, o).ok_or_else(bad)?;
                        o += 8;
                    }
                }
            }
            extra = &extra[4 + usize::from(n)..];
        }

        let full = decode_name(raw);
        let Some(name) = sanitize(&full) else { continue };
        if full.ends_with(['/', '\\']) {
            continue;
        }
        if flags & 1 != 0 {
            return Err(format!("'{name}' está cifrado"));
        }
        let l = usz(local.checked_add(shift).ok_or_else(bad)?)?;
        if le32(b, l) != Some(LOCAL) {
            return Err(bad());
        }
        let skip = |o| le16(b, l + o).map(usize::from).ok_or_else(bad);
        let from = l + 30 + skip(26)? + skip(28)?;
        let to = from.checked_add(usz(packed)?).ok_or_else(bad)?;
        let data = b.get(from..to).ok_or_else(|| format!("'{name}' está truncado"))?;
        out.push(Entry { name, data, method, size: usz(size)?, crc });
    }
    Ok(out)
}

/// UTF-8 si lo es; si no, la página de códigos 437 del formato original.
fn decode_name(raw: &[u8]) -> String {
    const HIGH: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐\
                        └┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";
    match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        Err(_) => raw
            .iter()
            .map(|&b| match b {
                0..=127 => b as char,
                _ => HIGH.chars().nth(usize::from(b) - 128).unwrap_or('_'),
            })
            .collect(),
    }
}

/// Ruta relativa sin `..`, unidades ni caracteres de control; `None` si no queda
/// nada utilizable.
fn sanitize(name: &str) -> Option<String> {
    let parts: Vec<String> = name
        .split(['/', '\\'])
        .map(|p| p.chars().filter(|c| !c.is_control() && *c != ':').collect::<String>())
        .filter(|p| !p.is_empty() && !p.trim().chars().all(|c| c == '.'))
        .collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut z = ZipWriter::new();
        z.add("hola.txt", b"hola");
        z.add("dir\\año/vacío", b"");
        z.add("grande.bin", &vec![7; 5 << 20]);
        z.add("fin", b"fin");
        let c = z.finish();
        assert!(c.len() > 1 && c.iter().all(|c| c.len() <= 5 << 20));
        c.concat()
    }

    #[test]
    fn ida_y_vuelta() {
        let z = sample();
        let want = vec![
            ("hola.txt".to_string(), b"hola".to_vec()),
            ("dir/año/vacío".into(), vec![]),
            ("grande.bin".into(), vec![7; 5 << 20]),
            ("fin".into(), b"fin".to_vec()),
        ];
        assert!(read(&z).unwrap() == want);
        // Con datos delante y comentario detrás.
        let mut p = [b"MZ basura", &z[..]].concat();
        let n = p.len();
        p[n - 2] = 3;
        p.extend(b"abc");
        assert!(read(&p).unwrap() == want);
        assert!(read(&ZipWriter::new().finish().concat()).unwrap().is_empty());
    }

    #[test]
    fn muchos_archivos_zip64() {
        let mut z = ZipWriter::new();
        for i in 0..70_000u32 {
            z.add(&i.to_string(), &i.to_le_bytes());
        }
        let r = read(&z.finish().concat()).unwrap();
        assert_eq!(r.len(), 70_000);
        assert_eq!(r[69_999], ("69999".into(), 69_999u32.to_le_bytes().to_vec()));
    }

    /// ZIP de una entrada deflate con el tamaño declarado que se indique.
    fn deflated(name: &[u8], data: &[u8], declared: u32) -> Vec<u8> {
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
        let mut z = ZipWriter::new();
        z.add("x", &packed);
        let mut z = z.finish().concat();
        let central = z.len() - 22 - 47;
        for (m, c, s) in [(8, 14, 22), (central + 10, central + 16, central + 24)] {
            z[m] = 8;
            z[c..c + 4].copy_from_slice(&crc32(0, data).to_le_bytes());
            z[s..s + 4].copy_from_slice(&declared.to_le_bytes());
        }
        // Sustituye el nombre de un byte en el directorio central.
        z.splice(central + 46..central + 47, name.iter().copied());
        z[central + 28] = name.len() as u8;
        let end = z.len() - 22;
        z[end + 12..end + 16].copy_from_slice(&(46 + name.len() as u32).to_le_bytes());
        z
    }

    #[test]
    fn deflate_y_bombas() {
        let data = vec![0u8; 3_000_000];
        let ok = deflated(b"a", &data, 3_000_000);
        assert!(read(&ok).unwrap() == vec![("a".to_string(), data.clone())]);
        assert!(read_limited(&ok, 2_999_999).is_err());
        // Declarar menos (o más) de lo real no permite eludir el límite.
        assert!(read(&deflated(b"a", &data, 100)).is_err());
        assert!(read(&deflated(b"a", &data, 3_000_001)).is_err());
    }

    #[test]
    fn nombres_peligrosos() {
        let name = |n: &[u8]| read(&deflated(n, b"1", 1)).unwrap().pop().map(|e| e.0);
        assert_eq!(name(b"../../etc/passwd").unwrap(), "etc/passwd");
        assert_eq!(name(b"C:\\Windows\\..\\x").unwrap(), "C/Windows/x");
        assert_eq!(name(b"/abs/./a\0b").unwrap(), "abs/ab");
        assert_eq!(name(b"a\xa4o").unwrap(), "año");
        assert_eq!(name(b"fin\xff").unwrap(), "fin\u{a0}");
        assert_eq!(name(b"carpeta/"), None);
        assert_eq!(name(b".."), None);
    }

    #[test]
    fn entradas_corruptas() {
        assert!(read(b"").is_err());
        assert!(read(&[0; 100]).is_err());
        let mut z = ZipWriter::new();
        z.add("a", b"12345");
        z.add("b", b"67890");
        let good = z.finish().concat();
        for n in 0..good.len() {
            assert!(read(&good[..n]).is_err());
        }
        let mut s = 99u32;
        for i in 0..good.len() * 200 {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            let mut g = good.clone();
            g[i % good.len()] = (s >> 24) as u8;
            g[(s >> 3) as usize % good.len()] = (s >> 16) as u8;
            let _ = read(&g);
        }
        let mut g = good.clone();
        g[31] ^= 1; // primer byte de datos
        assert!(read(&g).unwrap_err().contains("CRC"));
    }
}
