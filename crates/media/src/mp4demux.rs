//! Demultiplexor MP4/MOV (ISO-BMFF y QuickTime), progresivo y fragmentado.
//!
//! Solo se analizan los metadatos: quien llama recorre las cajas de primer
//! nivel con [`top_box`] leyendo cabeceras de 16 bytes, carga `moov` (y los
//! `moof` si los hay) y luego lee cada muestra por su posición en el archivo.
//!
//! Los tiempos entregados ya tienen aplicada la lista de edición: el instante 0
//! es el comienzo de la presentación. Puede haber muestras con `pts_us`
//! negativo (cebado de AAC/Opus, fotogramas previos a un recorte): hay que
//! decodificarlas y descartar su resultado.

use crate::aac;
use crate::bytes::{be16, be32, be64, boxes, find, fourcc};

/// Tope de muestras por pista. Equivale a más de 20 horas a 60 fps y evita que
/// un archivo malicioso agote la memoria declarando miles de millones.
const MAX_SAMPLES: usize = 5_000_000;
/// Fotogramas PCM por muestra entregada al agrupar audio sin comprimir.
const PCM_BLOCK: u64 = 8192;

#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    /// Posición absoluta en el archivo.
    pub offset: u64,
    pub size: u32,
    pub dts_us: i64,
    /// Instante de presentación, con la lista de edición aplicada.
    pub pts_us: i64,
    pub dur_us: i64,
    /// Punto de acceso aleatorio. Siempre `true` en audio.
    pub key: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackKind {
    Video,
    Audio,
    Other,
}

#[derive(Debug, Clone)]
pub struct Track {
    pub id: u32,
    pub kind: TrackKind,
    /// Cadena de códec de WebCodecs. Si el códec no tiene equivalente se
    /// entrega su código de cuatro caracteres (`isConfigSupported` lo rechaza).
    pub codec: String,
    /// Valor para `description` de WebCodecs; vacío si no corresponde.
    pub description: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Giro horario, en grados, que hay que aplicar al mostrar el vídeo.
    pub rotation: u32,
    pub sample_rate: u32,
    pub channels: u32,
    /// Fin de la presentación de la pista.
    pub duration_us: i64,
    pub samples: Vec<Sample>,
}

#[derive(Debug, Clone, Default)]
pub struct Movie {
    pub tracks: Vec<Track>,
    pub duration_us: i64,
    /// Estado de fragmentación, paralelo a `tracks`.
    frag: Vec<FragState>,
}

/// Lo que hace falta recordar de cada pista para interpretar sus `moof`.
#[derive(Debug, Clone, Default)]
struct FragState {
    timescale: u32,
    /// Ticks de medio que corresponden al inicio de la presentación.
    media_start: i64,
    /// Retardo inicial por ediciones vacías.
    empty_us: i64,
    next_dts: i64,
    def_dur: u32,
    def_size: u32,
    def_flags: u32,
}

impl FragState {
    fn us(&self, ticks: i64) -> i64 {
        to_us(ticks.saturating_sub(self.media_start), self.timescale).saturating_add(self.empty_us)
    }

    fn sample(&self, offset: u64, size: u32, dts: i64, cts: i32, dur: u32, key: bool) -> Sample {
        let pts = dts.saturating_add(i64::from(cts));
        let pts_us = self.us(pts);
        Sample {
            offset,
            size,
            dts_us: self.us(dts),
            pts_us,
            // Como diferencia de extremos para que los redondeos no se acumulen.
            dur_us: self.us(pts.saturating_add(i64::from(dur))).saturating_sub(pts_us),
            key,
        }
    }
}

/// Ticks a microsegundos, redondeando al más cercano.
fn to_us(ticks: i64, timescale: u32) -> i64 {
    let ts = i128::from(timescale.max(1));
    let v = (i128::from(ticks) * 1_000_000 + ts / 2).div_euclid(ts);
    v.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
}

/// Interpreta la cabecera de una caja de primer nivel.
///
/// `header` son los primeros 16 bytes (bastan 8 si la caja no usa tamaño de 64
/// bits) y `remaining` lo que queda de archivo desde su comienzo. Devuelve tipo,
/// longitud de cabecera y tamaño total, recortado a `remaining` para que un
/// `mdat` truncado siga siendo aprovechable.
pub fn top_box(header: &[u8], remaining: u64) -> Result<([u8; 4], u64, u64), String> {
    let size32 = be32(header, 0).ok_or("cabecera de caja incompleta")?;
    let kind: [u8; 4] = header
        .get(4..8)
        .and_then(|k| k.try_into().ok())
        .ok_or("cabecera de caja incompleta")?;
    if !kind.iter().all(|&c| (0x20..0x7f).contains(&c) || c == 0xa9) {
        return Err("no es un archivo MP4/MOV válido".into());
    }
    let (head, total) = match size32 {
        0 => (8, remaining),
        1 => (16, be64(header, 8).ok_or("cabecera de 64 bits incompleta")?),
        n => (8, u64::from(n)),
    };
    if total < head || remaining < head {
        return Err(format!("tamaño de caja '{}' no válido", fourcc(&kind)));
    }
    Ok((kind, head, total.min(remaining)))
}

/// Analiza una caja `moov` completa, cabecera incluida.
pub fn parse_moov(moov_box_bytes: &[u8]) -> Result<Movie, String> {
    let moov = find(moov_box_bytes, b"moov").ok_or("falta la caja moov o está truncada")?;
    if find(moov, b"cmov").is_some() {
        return Err("los índices comprimidos (cmov) no están soportados".into());
    }
    let (mut movie_ts, mut movie_dur) = (0u32, 0i64);
    if let Some(h) = find(moov, b"mvhd") {
        if let Some((ts, dur)) = time_header(h) {
            movie_ts = ts;
            movie_dur = dur;
        }
    }
    let mvex = find(moov, b"mvex");

    let mut movie = Movie::default();
    let mut first_err = None;
    for (_, trak) in boxes(moov).filter(|(k, _)| k == b"trak") {
        // Una pista dañada no impide usar las demás.
        match parse_trak(trak, movie_ts, mvex.is_some()) {
            Ok((t, mut f)) => {
                let trex = mvex.into_iter().flat_map(boxes).find(|(k, p)| k == b"trex" && be32(p, 4) == Some(t.id));
                if let Some((_, p)) = trex {
                    f.def_dur = be32(p, 12).unwrap_or(0);
                    f.def_size = be32(p, 16).unwrap_or(0);
                    f.def_flags = be32(p, 20).unwrap_or(0);
                }
                movie.tracks.push(t);
                movie.frag.push(f);
            }
            Err(e) => {
                first_err.get_or_insert(e);
            }
        }
    }
    if movie.tracks.is_empty() {
        return Err(first_err.unwrap_or_else(|| "el archivo no contiene pistas".into()));
    }
    update_duration(&mut movie);
    if movie.duration_us == 0 && movie_ts != 0 {
        let mehd = mvex.and_then(|m| find(m, b"mehd")).and_then(|p| match p.first()? {
            1 => be64(p, 4).map(|d| i64::try_from(d).unwrap_or(0)),
            _ => be32(p, 4).map(i64::from),
        });
        movie.duration_us = to_us(if movie_dur > 0 { movie_dur } else { mehd.unwrap_or(0) }, movie_ts);
    }
    Ok(movie)
}

fn update_duration(m: &mut Movie) {
    let av = m.tracks.iter().filter(|t| t.kind != TrackKind::Other).map(|t| t.duration_us).max();
    m.duration_us = m.duration_us.max(av.unwrap_or(0));
}

/// Escala y duración de `mvhd`/`mdhd`, que comparten disposición. Una duración
/// con todos los bits a uno significa «desconocida».
fn time_header(p: &[u8]) -> Option<(u32, i64)> {
    if *p.first()? == 1 {
        let d = be64(p, 24)?;
        Some((be32(p, 20)?, i64::try_from(d).unwrap_or(0)))
    } else {
        let d = be32(p, 16)?;
        Some((be32(p, 12)?, if d == u32::MAX { 0 } else { i64::from(d) }))
    }
}

/// Giro horario múltiplo de 90 a partir de la matriz de `tkhd`.
fn rotation(p: &[u8], at: usize) -> u32 {
    let m = |i: usize| f64::from(be32(p, at + i * 4).unwrap_or(0) as i32);
    let (a, b) = (m(0), m(1));
    if a == 0.0 && b == 0.0 {
        return 0;
    }
    let deg = b.atan2(a).to_degrees();
    ((deg / 90.0).round() as i32).rem_euclid(4) as u32 * 90
}

fn parse_trak(trak: &[u8], movie_ts: u32, fragmented: bool) -> Result<(Track, FragState), String> {
    let tkhd = find(trak, b"tkhd").ok_or("pista sin tkhd")?;
    let v1 = tkhd.first() == Some(&1);
    let id = be32(tkhd, if v1 { 20 } else { 12 }).ok_or("tkhd truncada")?;
    let matrix = if v1 { 52 } else { 40 };
    let mdia = find(trak, b"mdia").ok_or("pista sin mdia")?;
    let (timescale, media_dur) =
        find(mdia, b"mdhd").and_then(time_header).ok_or("pista sin mdhd válida")?;
    if timescale == 0 {
        return Err("escala de tiempo nula".into());
    }
    let kind = match find(mdia, b"hdlr").and_then(|h| h.get(8..12)) {
        Some(b"vide") => TrackKind::Video,
        Some(b"soun") => TrackKind::Audio,
        _ => TrackKind::Other,
    };
    let stbl = find(mdia, b"minf").and_then(|m| find(m, b"stbl"));
    let desc = match (kind, stbl.and_then(|s| find(s, b"stsd"))) {
        (_, None) if kind != TrackKind::Other => return Err("pista sin stsd".into()),
        (_, None) => Desc::default(),
        (_, Some(s)) => parse_stsd(s, kind)?,
    };

    let mut st = FragState { timescale, ..Default::default() };
    let mut edit_dur_us = 0i64;
    if let Some(elst) = find(trak, b"edts").and_then(|e| find(e, b"elst")) {
        edit_dur_us = apply_edits(elst, movie_ts, &mut st);
    }
    let samples = match stbl {
        Some(s) if kind != TrackKind::Other => build_samples(s, kind, desc.pcm_frame, &mut st, fragmented)?,
        _ => Vec::new(),
    };

    let (mut width, mut height, mut rot) = (0, 0, 0);
    if kind == TrackKind::Video {
        (width, height) = (desc.width, desc.height);
        if width == 0 || height == 0 {
            width = be32(tkhd, matrix + 36).unwrap_or(0) >> 16;
            height = be32(tkhd, matrix + 40).unwrap_or(0) >> 16;
        }
        rot = rotation(tkhd, matrix);
    }
    let end = samples.iter().map(|s| s.pts_us.saturating_add(s.dur_us)).max().unwrap_or(0);
    let duration_us = if edit_dur_us > 0 {
        edit_dur_us
    } else if end > 0 {
        end
    } else {
        st.us(media_dur).max(0)
    };
    let track = Track {
        id,
        kind,
        codec: desc.codec,
        description: desc.description,
        width,
        height,
        rotation: rot,
        sample_rate: desc.sample_rate,
        channels: desc.channels,
        duration_us,
        samples,
    };
    Ok((track, st))
}

/// Aplica las ediciones vacías iniciales y la primera edición real. Devuelve el
/// final de la presentación, o 0 si no está declarado (archivos fragmentados).
fn apply_edits(p: &[u8], movie_ts: u32, st: &mut FragState) -> i64 {
    let v1 = p.first() == Some(&1);
    let step = if v1 { 20 } else { 12 };
    let n = (be32(p, 4).unwrap_or(0) as usize).min(p.len().saturating_sub(8) / step);
    let (mut total, mut empty, mut real) = (0i64, 0i64, None);
    for i in 0..n {
        let o = 8 + i * step;
        let (dur, media) = if v1 {
            let d = i64::try_from(be64(p, o).unwrap_or(0)).unwrap_or(0);
            (d, be64(p, o + 8).unwrap_or(0) as i64)
        } else {
            (i64::from(be32(p, o).unwrap_or(0)), i64::from(be32(p, o + 4).unwrap_or(0) as i32))
        };
        total = total.saturating_add(dur);
        if media < 0 {
            if real.is_none() {
                empty = empty.saturating_add(dur);
            }
        } else if real.is_none() {
            real = Some((media, dur));
        }
    }
    let Some((media, dur)) = real else { return 0 };
    st.media_start = media;
    if movie_ts == 0 {
        return 0;
    }
    st.empty_us = to_us(empty, movie_ts);
    if dur == 0 { 0 } else { to_us(total, movie_ts) }
}

/// Tabla `stbl`: tras versión/flags y contador, `n` entradas de `step` bytes.
fn table<'a>(p: &'a [u8], head: usize, step: usize, name: &str) -> Result<&'a [u8], String> {
    let n = be32(p, head - 4).ok_or_else(|| format!("{name} truncada"))? as usize;
    n.checked_mul(step)
        .and_then(|len| p.get(head..head.checked_add(len)?))
        .ok_or_else(|| format!("{name} truncada"))
}

/// Recorre pares (repeticiones, valor) de `stts` y `ctts`.
struct Runs<'a> {
    data: &'a [u8],
    left: u32,
    value: u32,
}

impl<'a> Runs<'a> {
    fn new(data: &'a [u8]) -> Self {
        Runs { data, left: 0, value: 0 }
    }
    /// Valor de la muestra siguiente; agotada la tabla se repite `after`, o el
    /// último valor si es `None`.
    fn next(&mut self, after: Option<u32>) -> u32 {
        while self.left == 0 {
            match (be32(self.data, 0), be32(self.data, 4)) {
                (Some(n), Some(v)) => {
                    self.left = n;
                    self.value = v;
                    self.data = &self.data[8..];
                }
                _ => return after.unwrap_or(self.value),
            }
        }
        self.left -= 1;
        self.value
    }
}

fn build_samples(
    stbl: &[u8],
    kind: TrackKind,
    pcm_frame: u32,
    st: &mut FragState,
    fragmented: bool,
) -> Result<Vec<Sample>, String> {
    let get = |k: &[u8; 4]| find(stbl, k).ok_or_else(|| format!("falta la tabla {}", fourcc(k)));

    // Tamaños: `fixed` distinto de 0, o tabla con `bits` por entrada.
    let (fixed, count, sizes, bits) = if let Some(p) = find(stbl, b"stsz") {
        let fixed = be32(p, 4).ok_or("stsz truncada")?;
        let count = be32(p, 8).ok_or("stsz truncada")? as usize;
        let t = if fixed == 0 { table(p, 12, 4, "stsz")? } else { &[] };
        (fixed, count, t, 32)
    } else if let Some(p) = find(stbl, b"stz2") {
        let bits = usize::from(*p.get(7).ok_or("stz2 truncada")?);
        let count = be32(p, 8).ok_or("stz2 truncada")? as usize;
        if !matches!(bits, 4 | 8 | 16) {
            return Err("stz2 con tamaño de campo no válido".into());
        }
        if (p.len() - 12).saturating_mul(8) / bits < count {
            return Err("stz2 truncada".into());
        }
        (0, count, &p[12..], bits)
    } else if fragmented {
        return Ok(Vec::new());
    } else {
        return Err("falta la tabla stsz".into());
    };
    if count == 0 {
        return Ok(Vec::new());
    }

    let stts = table(get(b"stts")?, 8, 8, "stts")?;
    let stsc = table(get(b"stsc")?, 8, 12, "stsc")?;
    let (chunks, wide) = match find(stbl, b"stco") {
        Some(p) => (table(p, 8, 4, "stco")?, false),
        None => (table(get(b"co64")?, 8, 8, "co64")?, true),
    };
    let chunk_at = |i: usize| {
        if wide { be64(chunks, i * 8) } else { be32(chunks, i * 4).map(u64::from) }
    };
    let n_chunks = chunks.len() / if wide { 8 } else { 4 };
    let ctts = match find(stbl, b"ctts") {
        Some(p) => table(p, 8, 8, "ctts")?,
        None => &[],
    };
    let stss = match find(stbl, b"stss") {
        Some(p) if kind == TrackKind::Video => Some(table(p, 8, 4, "stss")?),
        _ => None,
    };

    // El PCM declara una muestra por fotograma de audio: se agrupan en bloques.
    let pcm = pcm_frame > 0 && fixed != 0;
    if !pcm && count > MAX_SAMPLES {
        return Err("la pista declara demasiadas muestras".into());
    }

    let mut out = Vec::with_capacity(if pcm { n_chunks } else { count });
    let mut durs = Runs::new(stts);
    let mut ctss = Runs::new(ctts);
    let (mut dts, mut si, mut sc, mut ss) = (0i64, 0usize, 0usize, 0usize);
    'chunks: for ci in 0..n_chunks {
        let mut offset = chunk_at(ci).ok_or("tabla de trozos truncada")?;
        while be32(stsc, (sc + 1) * 12).is_some_and(|first| first as usize <= ci + 1) {
            sc += 1;
        }
        let per_chunk = be32(stsc, sc * 12 + 4).ok_or("stsc vacía")?;
        if pcm {
            let mut left = u64::from(per_chunk).min((count - si) as u64);
            si += left as usize;
            let tick = clean_delta(Runs::new(stts).next(None));
            while left > 0 {
                let n = left.min(PCM_BLOCK) as u32;
                let size = n.saturating_mul(pcm_frame);
                if out.len() >= MAX_SAMPLES {
                    return Err("la pista declara demasiadas muestras".into());
                }
                let dur = n.saturating_mul(tick);
                out.push(st.sample(offset, size, dts, 0, dur, true));
                offset = offset.saturating_add(u64::from(size));
                dts = dts.saturating_add(i64::from(dur));
                left -= u64::from(n);
            }
            if si >= count {
                break;
            }
            continue;
        }
        for _ in 0..per_chunk {
            if si >= count {
                break 'chunks;
            }
            let size = match bits {
                _ if fixed != 0 => fixed,
                32 => be32(sizes, si * 4).unwrap_or(0),
                16 => be16(sizes, si * 2).map_or(0, u32::from),
                8 => sizes.get(si).map_or(0, |&v| u32::from(v)),
                _ => sizes.get(si / 2).map_or(0, |&v| u32::from(if si % 2 == 0 { v >> 4 } else { v & 15 })),
            };
            let dur = clean_delta(durs.next(None));
            // Muchos programas escriben desfases negativos también en la versión 0.
            let cts = ctss.next(Some(0)) as i32;
            let key = match stss {
                None => true,
                Some(t) => {
                    while be32(t, ss * 4).is_some_and(|n| (n as usize) < si + 1) {
                        ss += 1;
                    }
                    be32(t, ss * 4) == Some(si as u32 + 1)
                }
            };
            // Una muestra vacía significa «repetir la anterior»: no se decodifica.
            if size > 0 {
                out.push(st.sample(offset, size, dts, cts, dur, key));
            }
            offset = offset.saturating_add(u64::from(size));
            dts = dts.saturating_add(i64::from(dur));
            si += 1;
        }
    }
    st.next_dts = dts;
    Ok(out)
}

/// Algunos archivos contienen deltas «negativos»; se tratan como mínimos.
fn clean_delta(d: u32) -> u32 {
    if d > i32::MAX as u32 { 1 } else { d }
}

// ---------------------------------------------------------------------------
// Descripciones de muestra (stsd)

#[derive(Default)]
struct Desc {
    codec: String,
    description: Vec<u8>,
    width: u32,
    height: u32,
    sample_rate: u32,
    channels: u32,
    /// Bytes por fotograma si el audio es PCM; 0 en otro caso.
    pcm_frame: u32,
}

fn parse_stsd(stsd: &[u8], kind: TrackKind) -> Result<Desc, String> {
    let entries = stsd.get(8..).ok_or("stsd truncada")?;
    let Some((cc, p)) = boxes(entries).next() else {
        return if kind == TrackKind::Other { Ok(Desc::default()) } else { Err("stsd vacía".into()) };
    };
    match kind {
        TrackKind::Video => parse_visual(&cc, p),
        TrackKind::Audio => parse_audio(&cc, p, stsd.first() == Some(&1)),
        TrackKind::Other => Ok(Desc { codec: fourcc(&cc), ..Default::default() }),
    }
}

fn parse_visual(cc: &[u8; 4], p: &[u8]) -> Result<Desc, String> {
    let ext = p.get(78..).ok_or("descripción de vídeo truncada")?;
    let mut d = Desc {
        codec: fourcc(cc),
        width: be16(p, 24).map_or(0, u32::from),
        height: be16(p, 26).map_or(0, u32::from),
        ..Default::default()
    };
    if let (b"avc1" | b"avc3" | b"dva1" | b"dvav", Some(c)) = (cc, find(ext, b"avcC")) {
        let b = c.get(1..4).ok_or("avcC truncada")?;
        let name = if matches!(cc, b"avc1" | b"dva1") { "avc1" } else { "avc3" };
        d.codec = format!("{name}.{:02X}{:02X}{:02X}", b[0], b[1], b[2]);
        d.description = c.to_vec();
    } else if let (b"hvc1" | b"hev1" | b"dvh1" | b"dvhe", Some(c)) = (cc, find(ext, b"hvcC")) {
        let name = if matches!(cc, b"hvc1" | b"dvh1") { "hvc1" } else { "hev1" };
        d.codec = hevc_string(name, c).ok_or("hvcC truncada")?;
        d.description = c.to_vec();
    } else if let (b"vp09" | b"vp08", Some(c)) = (cc, find(ext, b"vpcC")) {
        let c = c.get(4..11).ok_or("vpcC truncada")?;
        d.codec = if cc == b"vp08" {
            "vp8".into()
        } else {
            format!(
                "vp09.{:02}.{:02}.{:02}.{:02}.{:02}.{:02}.{:02}.{:02}",
                c[0], c[1], c[2] >> 4, c[2] >> 1 & 7, c[3], c[4], c[5], c[2] & 1
            )
        };
    } else if let (b"av01", Some(c)) = (cc, find(ext, b"av1C")) {
        let c = c.get(1..3).ok_or("av1C truncada")?;
        let (profile, level) = (c[0] >> 5, c[0] & 31);
        let tier = if c[1] & 0x80 != 0 { 'H' } else { 'M' };
        let depth = match (c[1] & 0x40 != 0, c[1] & 0x20 != 0) {
            (false, _) => 8,
            (true, true) if profile == 2 => 12,
            _ => 10,
        };
        d.codec = format!("av01.{profile}.{level:02}{tier}.{depth:02}");
    }
    Ok(d)
}

/// Cadena de HEVC según el anexo E de ISO/IEC 14496-15.
fn hevc_string(name: &str, c: &[u8]) -> Option<String> {
    let p = *c.get(1)?;
    let space = ["", "A", "B", "C"][usize::from(p >> 6)];
    let tier = if p & 0x20 != 0 { 'H' } else { 'L' };
    let compat = be32(c, 2)?.reverse_bits();
    let cons = c.get(6..12)?;
    let mut s = format!("{name}.{space}{}.{compat:X}.{tier}{}", p & 31, c.get(12)?);
    let used = cons.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    for b in &cons[..used] {
        s.push_str(&format!(".{b:X}"));
    }
    Some(s)
}

fn parse_audio(cc: &[u8; 4], p: &[u8], iso_v1: bool) -> Result<Desc, String> {
    let version = be16(p, 8).ok_or("descripción de audio truncada")?;
    let mut d = Desc {
        codec: fourcc(cc),
        channels: be16(p, 16).map_or(0, u32::from),
        sample_rate: be32(p, 24).ok_or("descripción de audio truncada")? >> 16,
        ..Default::default()
    };
    let mut bits = be16(p, 18).map_or(16, u32::from);
    // Las descripciones v1 y v2 de QuickTime añaden campos antes de las cajas.
    let (mut float, mut big) = (false, true);
    let mut ext_at = 28;
    match version {
        1 if !iso_v1 => ext_at = 44,
        2 => {
            ext_at = 64;
            let rate = be64(p, 32).map_or(0.0, f64::from_bits);
            if rate.is_finite() && rate >= 1.0 {
                d.sample_rate = rate as u32;
            }
            d.channels = be32(p, 40).unwrap_or(0);
            bits = be32(p, 48).unwrap_or(0);
            let flags = be32(p, 52).unwrap_or(0);
            float = flags & 1 != 0;
            big = flags & 2 != 0;
        }
        _ => {}
    }
    let mut ext = p.get(ext_at..).unwrap_or(&[]);
    // Hay archivos ISO marcados como v1 sin los campos extra, y al revés.
    if boxes(ext).next().is_none() {
        for alt in [28, 44, 64] {
            if let Some(e) = p.get(alt..).filter(|e| boxes(e).next().is_some()) {
                ext = e;
                break;
            }
        }
    }
    // En QuickTime la configuración va anidada dentro de `wave`.
    let wave = find(ext, b"wave");
    let child = |k: &[u8; 4]| find(ext, k).or_else(|| wave.and_then(|w| find(w, k)));

    match cc {
        b"mp4a" => {
            match child(b"esds").and_then(|e| parse_esds(e.get(4..)?)) {
                Some((oti, asc)) => apply_esds(&mut d, oti, asc),
                None => d.codec = "mp4a.40.2".into(),
            }
            if d.codec.starts_with("mp4a.40") && d.description.is_empty() && d.sample_rate > 0 {
                d.description = aac::make_asc(2, d.sample_rate, d.channels);
            }
        }
        b".mp3" | b"ms\0U" => d.codec = "mp3".into(),
        b"Opus" => {
            d.codec = "opus".into();
            d.sample_rate = 48000;
            if let Some(o) = child(b"dOps") {
                d.description = opus_head(o).ok_or("dOps truncada")?;
                d.channels = u32::from(o[1]);
            }
        }
        b"fLaC" => {
            d.codec = "flac".into();
            if let Some(b) = child(b"dfLa").and_then(|b| b.get(4..)) {
                // La frecuencia real vive en STREAMINFO (20 bits).
                if let Some(r) = be32(b, 14).map(|v| v >> 12).filter(|&r| r > 0) {
                    d.sample_rate = r;
                }
                d.description = [b"fLaC", b].concat();
            }
        }
        b"sowt" => pcm(&mut d, bits, false, false),
        b"twos" | b"raw " if bits == 8 && cc == b"raw " => pcm(&mut d, 8, false, false),
        b"twos" | b"in24" | b"in32" | b"fl32" | b"fl64" => {
            let bits = match cc {
                b"in24" => 24,
                b"in32" | b"fl32" => 32,
                b"fl64" => 64,
                _ => bits,
            };
            let little = child(b"enda").and_then(|e| be16(e, 0)) == Some(1);
            pcm(&mut d, bits, cc[0] == b'f', !little);
        }
        b"lpcm" => pcm(&mut d, bits, float, big),
        b"ipcm" | b"fpcm" => {
            let c = child(b"pcmC").and_then(|c| c.get(4..6));
            let little = c.is_some_and(|c| c[0] & 1 != 0);
            pcm(&mut d, c.map_or(bits, |c| u32::from(c[1])), cc == b"fpcm", !little);
        }
        b"alaw" | b"ulaw" => d.pcm_frame = d.channels,
        _ => {}
    }
    Ok(d)
}

/// Nombre WebCodecs del PCM. Las variantes *big-endian* no tienen equivalente y
/// conservan el código original del archivo.
fn pcm(d: &mut Desc, bits: u32, float: bool, big: bool) {
    d.pcm_frame = d.channels.saturating_mul(bits.div_ceil(8));
    if big && bits > 8 {
        return;
    }
    d.codec = match (bits, float) {
        (8, _) if d.codec == "raw" => "pcm-u8",
        (16, false) => "pcm-s16",
        (24, false) => "pcm-s24",
        (32, false) => "pcm-s32",
        (32, true) => "pcm-f32",
        _ => return,
    }
    .into();
}

/// `dOps` (big-endian) → cabecera `OpusHead` (little-endian).
fn opus_head(o: &[u8]) -> Option<Vec<u8>> {
    let mut h = b"OpusHead\x01".to_vec();
    h.push(*o.get(1)?);
    h.extend(be16(o, 2)?.to_le_bytes());
    h.extend(be32(o, 4)?.to_le_bytes());
    h.extend(be16(o, 8)?.to_le_bytes());
    let family = *o.get(10)?;
    h.push(family);
    if family != 0 {
        h.extend(o.get(11..13 + usize::from(o[1]))?);
    }
    Some(h)
}

/// Cabecera de descriptor MPEG-4: etiqueta y longitud de 1 a 4 bytes. Devuelve
/// la etiqueta, su contenido y lo que sigue. Las longitudes excesivas se
/// recortan, porque hay programas que las escriben mal.
fn descriptor(b: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let tag = *b.first()?;
    let (mut len, mut i) = (0usize, 1);
    loop {
        let c = *b.get(i)?;
        len = len << 7 | usize::from(c & 0x7f);
        i += 1;
        if c & 0x80 == 0 || i == 5 {
            break;
        }
    }
    let rest = &b[i..];
    let (body, after) = rest.split_at(len.min(rest.len()));
    Some((tag, body, after))
}

/// Tipo de objeto y configuración específica del decodificador.
fn parse_esds(b: &[u8]) -> Option<(u8, &[u8])> {
    let (tag, mut b, _) = descriptor(b)?;
    if tag == 3 {
        let flags = *b.get(2)?;
        let mut skip = 3;
        if flags & 0x80 != 0 {
            skip += 2;
        }
        if flags & 0x40 != 0 {
            skip += 1 + usize::from(*b.get(skip)?);
        }
        if flags & 0x20 != 0 {
            skip += 2;
        }
        b = b.get(skip..)?;
    } else if tag != 4 {
        return None;
    }
    let cfg = if tag == 3 { descriptor(b).filter(|d| d.0 == 4)?.1 } else { b };
    let oti = *cfg.first()?;
    let dsi = cfg.get(13..).and_then(descriptor).filter(|d| d.0 == 5).map_or(&[][..], |d| d.1);
    Some((oti, dsi))
}

fn apply_esds(d: &mut Desc, oti: u8, dsi: &[u8]) {
    d.codec = match oti {
        0x40 => {
            let asc = aac::parse_asc(dsi);
            if let Some(a) = asc {
                if a.sample_rate > 0 {
                    d.sample_rate = a.sample_rate;
                }
                if a.channels > 0 {
                    d.channels = a.channels;
                }
            }
            d.description = dsi.to_vec();
            format!("mp4a.40.{}", asc.map_or(2, |a| a.aot))
        }
        // AAC de MPEG-2: mismos datos que AAC-LC.
        0x66..=0x68 => {
            d.description = dsi.to_vec();
            "mp4a.40.2".into()
        }
        0x69 | 0x6b => "mp3".into(),
        0xa5 => "ac-3".into(),
        0xa6 => "ec-3".into(),
        n => format!("mp4a.{n:02X}"),
    };
}

// ---------------------------------------------------------------------------
// Fragmentos

/// Añade a `movie` las muestras de una caja `moof` completa. `moof_offset` es la
/// posición de la caja en el archivo. Los fragmentos se pasan en orden.
pub fn parse_moof(movie: &mut Movie, moof_bytes: &[u8], moof_offset: u64) -> Result<(), String> {
    let moof = find(moof_bytes, b"moof").ok_or("falta la caja moof o está truncada")?;
    // Sin base explícita, cada traf continúa donde acabaron los datos del previo.
    let mut implicit_base = moof_offset;
    for (_, traf) in boxes(moof).filter(|(k, _)| k == b"traf") {
        implicit_base = parse_traf(movie, traf, moof_offset, implicit_base)?;
    }
    update_duration(movie);
    Ok(())
}

fn parse_traf(movie: &mut Movie, traf: &[u8], moof_offset: u64, implicit_base: u64) -> Result<u64, String> {
    let tfhd = find(traf, b"tfhd").ok_or("traf sin tfhd")?;
    let flags = be32(tfhd, 0).ok_or("tfhd truncada")?;
    let id = be32(tfhd, 4).ok_or("tfhd truncada")?;
    let Some(idx) = movie.tracks.iter().position(|t| t.id == id) else {
        return Ok(implicit_base);
    };
    let Some(st) = movie.frag.get_mut(idx) else { return Ok(implicit_base) };
    let track = &mut movie.tracks[idx];
    let is_video = track.kind == TrackKind::Video;

    let mut base = if flags & 0x2_0000 != 0 { moof_offset } else { implicit_base };
    let mut pos = 8;
    if flags & 1 != 0 {
        base = be64(tfhd, pos).ok_or("tfhd truncada")?;
        pos += 8;
    }
    if flags & 2 != 0 {
        pos += 4;
    }
    let mut opt = |bit: u32, default: u32| -> Result<u32, String> {
        if flags & bit == 0 {
            return Ok(default);
        }
        let v = be32(tfhd, pos).ok_or("tfhd truncada")?;
        pos += 4;
        Ok(v)
    };
    let def_dur = opt(0x8, st.def_dur)?;
    let def_size = opt(0x10, st.def_size)?;
    let def_flags = opt(0x20, st.def_flags)?;

    if let Some(t) = find(traf, b"tfdt") {
        let v = if t.first() == Some(&1) { be64(t, 4) } else { be32(t, 4).map(u64::from) };
        st.next_dts = v.and_then(|v| i64::try_from(v).ok()).ok_or("tfdt no válida")?;
    }

    let mut offset = base;
    for (_, trun) in boxes(traf).filter(|(k, _)| k == b"trun") {
        let fl = be32(trun, 0).ok_or("trun truncada")?;
        let count = be32(trun, 4).ok_or("trun truncada")? as usize;
        let mut pos = 8;
        if fl & 1 != 0 {
            let rel = be32(trun, pos).ok_or("trun truncada")? as i32;
            offset = base.saturating_add_signed(i64::from(rel));
            pos += 4;
        }
        let mut first_flags = None;
        if fl & 4 != 0 {
            first_flags = Some(be32(trun, pos).ok_or("trun truncada")?);
            pos += 4;
        }
        let step = [0x100, 0x200, 0x400, 0x800].iter().filter(|&&b| fl & b != 0).count() * 4;
        let rows = trun.get(pos..).ok_or("trun truncada")?;
        if rows.len() / step.max(1) < count && step > 0 {
            return Err("trun truncada".into());
        }
        if count > MAX_SAMPLES - track.samples.len().min(MAX_SAMPLES) {
            return Err("la pista declara demasiadas muestras".into());
        }
        if step == 0 && def_size == 0 {
            continue;
        }
        track.samples.reserve(count);
        for i in 0..count {
            let mut at = i * step;
            let mut field = |bit: u32| {
                (fl & bit != 0).then(|| {
                    at += 4;
                    be32(rows, at - 4).unwrap_or(0)
                })
            };
            let dur = clean_delta(field(0x100).unwrap_or(def_dur));
            let size = field(0x200).unwrap_or(def_size);
            let sample_flags = field(0x400);
            let cts = field(0x800).unwrap_or(0) as i32;
            let f = match (i, first_flags) {
                (0, Some(f)) => f,
                _ => sample_flags.unwrap_or(def_flags),
            };
            // Bit 16: «no es un punto de sincronización».
            let key = !is_video || f & 0x1_0000 == 0;
            if size > 0 && track.kind != TrackKind::Other {
                let s = st.sample(offset, size, st.next_dts, cts, dur, key);
                track.duration_us = track.duration_us.max(s.pts_us.saturating_add(s.dur_us));
                track.samples.push(s);
            }
            offset = offset.saturating_add(u64::from(size));
            st.next_dts = st.next_dts.saturating_add(i64::from(dur));
        }
    }
    Ok(offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend(kind);
        v.extend(body);
        v
    }
    fn words(w: &[u32]) -> Vec<u8> {
        w.iter().flat_map(|v| v.to_be_bytes()).collect()
    }

    /// `moov` mínimo con una pista; `stbl_extra` son las tablas tras `stsd`.
    fn moov(handler: &[u8; 4], edts: &[u8], entry: &[u8], tables: &[u8], extra: &[u8]) -> Vec<u8> {
        let mvhd = bx(b"mvhd", &words(&[0, 0, 0, 1000, 0]));
        let mut tk = vec![0u32; 21];
        tk[3] = 7;
        // Matriz de giro horario de 90 grados.
        tk[10] = 0;
        tk[11] = 0x1_0000;
        tk[13] = (-0x1_0000i32) as u32;
        let tkhd = bx(b"tkhd", &words(&tk));
        let mdhd = bx(b"mdhd", &words(&[0, 0, 0, 10, 0, 0]));
        let mut h = words(&[0, 0]);
        h.extend(handler);
        h.extend([0; 13]);
        let hdlr = bx(b"hdlr", &h);
        let stsd = bx(b"stsd", &[words(&[0, 1]), entry.to_vec()].concat());
        let stbl = bx(b"stbl", &[stsd, tables.to_vec()].concat());
        let mdia = bx(b"mdia", &[mdhd, hdlr, bx(b"minf", &stbl)].concat());
        let trak = bx(b"trak", &[tkhd, edts.to_vec(), mdia].concat());
        bx(b"moov", &[mvhd, trak, extra.to_vec()].concat())
    }

    fn video_entry() -> Vec<u8> {
        let mut p = vec![0u8; 78];
        p[24..28].copy_from_slice(&[0, 64, 0, 48]);
        p.extend(bx(b"avcC", &[1, 0x64, 0, 0x1f, 0xff]));
        bx(b"avc1", &p)
    }

    fn tables(sizes: Vec<u8>) -> Vec<u8> {
        [
            bx(b"stts", &words(&[0, 2, 2, 1, 2, 3])),
            bx(b"ctts", &words(&[1 << 24, 2, 1, 5, 1, (-1i32) as u32])),
            bx(b"stsc", &words(&[0, 2, 1, 1, 1, 2, 3, 1])),
            sizes,
            bx(b"co64", &[words(&[0, 2]), 5_000_000_000u64.to_be_bytes().to_vec(), 600u64.to_be_bytes().to_vec()].concat()),
            bx(b"stss", &words(&[0, 2, 1, 4])),
        ]
        .concat()
    }

    #[test]
    fn tablas_edicion_y_giro() {
        // Edición vacía de 0,5 s y comienzo del medio en el tick 5 (0,5 s).
        let edts = bx(b"edts", &bx(b"elst", &words(&[0, 2, 500, u32::MAX, 0x1_0000, 800, 5, 0x1_0000])));
        let variants = [
            bx(b"stsz", &words(&[0, 0, 4, 10, 3, 12, 13])),
            bx(b"stz2", &[words(&[0, 4, 4]), vec![0xa3, 0xcd]].concat()),
            bx(b"stz2", &[words(&[0, 8, 4]), vec![10, 3, 12, 13]].concat()),
            bx(b"stz2", &[words(&[0, 16, 4]), vec![0, 10, 0, 3, 0, 12, 0, 13]].concat()),
        ];
        for sz in variants {
            let m = parse_moov(&moov(b"vide", &edts, &video_entry(), &tables(sz), &[])).unwrap();
            let t = &m.tracks[0];
            assert_eq!((t.id, t.width, t.height, t.rotation), (7, 64, 48, 90));
            assert_eq!(t.codec, "avc1.64001F");
            assert_eq!(t.description, [1, 0x64, 0, 0x1f, 0xff]);
            assert_eq!(t.duration_us, 1_300_000);
            let got: Vec<_> = t.samples.iter().map(|s| (s.offset, s.size, s.dts_us, s.pts_us, s.dur_us, s.key)).collect();
            assert_eq!(
                got,
                vec![
                    (5_000_000_000, 10, 0, 500_000, 100_000, true),
                    (600, 3, 100_000, 0, 100_000, false),
                    (603, 12, 200_000, 200_000, 300_000, false),
                    (615, 13, 500_000, 500_000, 300_000, true),
                ]
            );
        }
    }

    #[test]
    fn cabeceras_de_primer_nivel() {
        assert_eq!(top_box(b"\0\0\0\x18ftypisom\0\0\0\0", 100), Ok((*b"ftyp", 8, 24)));
        assert_eq!(top_box(b"\0\0\0\0mdat", 100), Ok((*b"mdat", 8, 100)));
        let mut h = b"\0\0\0\x01mdat".to_vec();
        h.extend(6_000_000_000u64.to_be_bytes());
        assert_eq!(top_box(&h, 7_000_000_000), Ok((*b"mdat", 16, 6_000_000_000)));
        assert_eq!(top_box(&h, 50), Ok((*b"mdat", 16, 50)));
        assert!(top_box(&h[..8], 50).is_err());
        assert!(top_box(b"\0\0\0\x04mdat", 50).is_err());
        assert!(top_box(b"\x1a\x45\xdf\xa3\x01\0\0\0", 50).is_err());
        assert!(top_box(b"", 50).is_err());
    }

    #[test]
    fn fragmentos_con_valores_por_defecto() {
        let mvex = bx(b"mvex", &bx(b"trex", &words(&[0, 7, 1, 2, 100, 0x1_0000])));
        let init = moov(b"vide", &[], &video_entry(), &[], &mvex);
        let mut m = parse_moov(&init).unwrap();
        assert!(m.tracks[0].samples.is_empty());
        let traf = |tfhd: &[u32], rest: Vec<u8>| bx(b"traf", &[bx(b"tfhd", &words(tfhd)), rest].concat());
        // Dos traf: el segundo sin base explícita continúa al primero.
        let a = traf(&[0, 7], [bx(b"tfdt", &words(&[0, 20])), bx(b"trun", &words(&[5, 2, 200, 0]))].concat());
        let b = traf(&[0x8, 7, 3], bx(b"trun", &words(&[0xA00, 1, 55, 4])));
        parse_moof(&mut m, &bx(b"moof", &[a, b].concat()), 1000).unwrap();
        let got: Vec<_> = m.tracks[0].samples.iter().map(|s| (s.offset, s.size, s.dts_us, s.pts_us, s.dur_us, s.key)).collect();
        assert_eq!(
            got,
            vec![
                (1200, 100, 2_000_000, 2_000_000, 200_000, true),
                (1300, 100, 2_200_000, 2_200_000, 200_000, false),
                (1400, 55, 2_400_000, 2_800_000, 300_000, false),
            ]
        );
        assert_eq!(m.duration_us, 3_100_000);
        // Base explícita y base relativa al moof.
        let c = traf(&[1, 7, 1, 0], bx(b"trun", &words(&[1, 1, 8])));
        let d = traf(&[0x2_0000, 7], bx(b"trun", &words(&[1, 1, 16])));
        parse_moof(&mut m, &bx(b"moof", &[c, d].concat()), 5000).unwrap();
        let o: Vec<_> = m.tracks[0].samples[3..].iter().map(|s| s.offset).collect();
        assert_eq!(o, vec![(1 << 32) + 8, 5016]);
    }

    #[test]
    fn declaraciones_abusivas() {
        let t = |count: u32| {
            [
                bx(b"stts", &words(&[0, 1, u32::MAX, 1])),
                bx(b"stsc", &words(&[0, 1, 1, u32::MAX, 1])),
                bx(b"stsz", &words(&[0, 1, count])),
                bx(b"stco", &words(&[0, 1, 0])),
            ]
            .concat()
        };
        assert!(parse_moov(&moov(b"vide", &[], &video_entry(), &t(u32::MAX), &[])).is_err());
        assert!(parse_moov(&moov(b"vide", &[], &video_entry(), &t(9), &[])).is_ok());
        // Tabla que afirma tener más entradas de las presentes.
        let bad = tables(bx(b"stsz", &words(&[0, 0, u32::MAX, 1])));
        assert!(parse_moov(&moov(b"vide", &[], &video_entry(), &bad, &[])).is_err());
    }

    #[test]
    fn audio_quicktime_y_pcm() {
        let esds = {
            let mut e = vec![0, 0, 0, 0, 3, 0x80, 0x80, 0x80, 34, 0, 0, 0, 4, 0x80, 0x80, 0x80, 20, 0x40, 0x15];
            e.extend([0; 11]);
            e.extend([5, 0x80, 0x80, 0x80, 2, 0x12, 0x10, 6, 1, 2]);
            bx(b"esds", &e)
        };
        let mut head = vec![0u8; 28];
        head[17] = 2;
        head[19] = 16;
        head[24..26].copy_from_slice(&8000u16.to_be_bytes());
        let t = [
            bx(b"stts", &words(&[0, 1, 20000, 1])),
            bx(b"stsc", &words(&[0, 1, 1, 15000, 1])),
            bx(b"stsz", &words(&[0, 1, 20000])),
            bx(b"stco", &words(&[0, 2, 100, 90000])),
        ]
        .concat();
        // Versión 1 con la caja `wave`, y la misma con cabecera v0 normal.
        let mut v1 = head.clone();
        v1[9] = 1;
        v1.extend([0; 16]);
        v1.extend(bx(b"wave", &[bx(b"frma", b"mp4a"), esds.clone(), vec![0, 0, 0, 8, 0, 0, 0, 0]].concat()));
        let v0 = [head.clone(), esds].concat();
        for e in [v1, v0] {
            let m = parse_moov(&moov(b"soun", &[], &bx(b"mp4a", &e), &[], &bx(b"mvex", &[]))).unwrap();
            let a = &m.tracks[0];
            assert_eq!((a.codec.as_str(), a.sample_rate, a.channels), ("mp4a.40.2", 44100, 2));
            assert_eq!(a.description, [0x12, 0x10]);
        }
        let m = parse_moov(&moov(b"soun", &[], &bx(b"sowt", &head), &t, &[])).unwrap();
        let a = &m.tracks[0];
        assert_eq!(a.codec, "pcm-s16");
        let got: Vec<_> = a.samples.iter().map(|s| (s.offset, s.size)).collect();
        assert_eq!(got, vec![(100, 8192 * 4), (100 + 8192 * 4, 6808 * 4), (90000, 5000 * 4)]);
    }

    /// Recorta y corrompe entradas válidas: nunca debe haber pánico.
    #[test]
    fn entradas_corruptas() {
        let edts = bx(b"edts", &bx(b"elst", &words(&[0, 1, 500, 2, 0x1_0000])));
        let mvex = bx(b"mvex", &bx(b"trex", &words(&[0, 7, 1, 2, 100, 0])));
        let good = moov(b"vide", &edts, &video_entry(), &tables(bx(b"stsz", &words(&[0, 0, 4, 10, 3, 12, 13]))), &mvex);
        let moof = bx(b"moof", &bx(b"traf", &[bx(b"tfhd", &words(&[0, 7])), bx(b"trun", &words(&[0xF05, 1, 8, 0, 1, 2, 3, 4]))].concat()));
        for n in 0..good.len() {
            let _ = parse_moov(&good[..n]);
        }
        let mut seed = 12345u32;
        let mut rnd = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        let base = parse_moov(&good).unwrap();
        for _ in 0..40_000 {
            let mut g = good.clone();
            let mut f = moof.clone();
            for _ in 0..1 + rnd() % 4 {
                let (i, v) = (rnd() as usize, [0, 1, 0x7f, 0x80, 0xff, rnd() as u8][rnd() as usize % 6]);
                let (gl, fl) = (g.len(), f.len());
                g[i % gl] = v;
                f[i % fl] = v;
            }
            let _ = parse_moov(&g);
            let _ = parse_moof(&mut base.clone(), &f, u64::from(rnd()) << 32);
        }
    }
}
