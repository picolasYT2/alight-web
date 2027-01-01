//! Multiplexor MP4 *faststart* (`ftyp` + `moov` + `mdat`).
//!
//! Los datos codificados se copian una sola vez, al llegar, en bloques de como
//! mucho medio segundo (o unos 4 MB) por pista. Cada bloque es un «trozo» MP4; al
//! terminar solo se reordenan para intercalar audio y vídeo, de modo que nunca
//! hay dos copias del medio ni una asignación contigua gigante.

use crate::aac;
use crate::bytes::{be16, be32, le16, le32};

/// Duración máxima de cada trozo antes de alternar con la otra pista.
const CHUNK_US: i64 = 500_000;
/// Tamaño objetivo de los bloques de salida.
const CHUNK_BYTES: usize = 4 << 20;
/// Muestras que el decodificador Opus descarta si el codificador no lo indica.
const OPUS_PRE_SKIP: u16 = 312;

#[derive(Debug, Clone, Default)]
pub struct VideoCfg {
    /// `avc1…`, `hvc1…`, `vp09…` o `av01…`.
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    /// `decoderConfig.description` (avcC/hvcC). Para VP9 y AV1 puede ir vacío.
    pub description: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct AudioCfg {
    /// `mp4a.40.2` u `opus`.
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u32,
    /// AudioSpecificConfig, u `OpusHead` (o vacío) para Opus.
    pub description: Vec<u8>,
}

#[derive(Debug, Clone, Copy)]
struct Unit {
    size: u32,
    pts_us: i64,
    dur_us: i64,
    key: bool,
}

#[derive(Debug, Default)]
struct Piece {
    first: usize,
    count: u32,
    data: Vec<u8>,
}

/// Muestras de una pista en orden de decodificación.
#[derive(Debug, Default)]
struct Store {
    units: Vec<Unit>,
    pieces: Vec<Piece>,
    /// Duración del trozo en curso; `None` si hay que empezar otro.
    open_us: Option<i64>,
}

impl Store {
    fn push(&mut self, data: &[u8], unit: Unit, nominal_us: i64) {
        if self.open_us.is_none() {
            self.pieces.push(Piece { first: self.units.len(), ..Default::default() });
        }
        let Some(p) = self.pieces.last_mut() else { return };
        p.data.extend_from_slice(data);
        p.count += 1;
        self.units.push(unit);
        let dur = if unit.dur_us > 0 { unit.dur_us } else { nominal_us };
        let open = self.open_us.unwrap_or(0).saturating_add(dur);
        if open >= CHUNK_US || p.data.len() >= CHUNK_BYTES {
            p.data.shrink_to_fit();
            self.open_us = None;
        } else {
            self.open_us = Some(open);
        }
    }
}

/// Acumula muestras codificadas y produce el archivo con [`Muxer::finish`].
#[derive(Debug)]
pub struct Muxer {
    video: Option<(VideoCfg, Store)>,
    audio: Option<(AudioCfg, Store)>,
    /// Primer error detectado al añadir datos; se comunica en `finish`.
    error: Option<String>,
}

impl Muxer {
    pub fn new(video: Option<VideoCfg>, audio: Option<AudioCfg>) -> Self {
        Muxer {
            video: video.map(|mut v| {
                v.fps_num = if v.fps_num == 0 { 30 } else { v.fps_num };
                v.fps_den = v.fps_den.max(1);
                (v, Store::default())
            }),
            audio: audio.map(|a| (a, Store::default())),
            error: None,
        }
    }

    /// Fija la configuración que WebCodecs entrega con el primer fotograma.
    pub fn set_video_description(&mut self, d: &[u8]) {
        if let Some((v, _)) = &mut self.video {
            v.description = d.to_vec();
        }
    }

    pub fn set_audio_description(&mut self, d: &[u8]) {
        if let Some((a, _)) = &mut self.audio {
            a.description = d.to_vec();
        }
    }

    /// Añade un fotograma codificado, en orden de decodificación. Con
    /// `dur_us <= 0` se usa la duración nominal del proyecto.
    pub fn add_video(&mut self, data: &[u8], pts_us: i64, dur_us: i64, key: bool) {
        let Some((v, s)) = &mut self.video else {
            self.fail("se añadió vídeo a un archivo sin pista de vídeo");
            return;
        };
        let nominal = (i64::from(v.fps_den) * 1_000_000 / i64::from(v.fps_num)).max(1);
        match u32::try_from(data.len()) {
            Ok(0) => {}
            Ok(size) => s.push(data, Unit { size, pts_us, dur_us, key }, nominal),
            Err(_) => self.fail("fotograma demasiado grande"),
        }
    }

    /// Añade un paquete de audio. Un `pts_us` negativo marca cebado del
    /// codificador, que se recorta mediante la lista de edición.
    pub fn add_audio(&mut self, data: &[u8], pts_us: i64, dur_us: i64) {
        let Some((_, s)) = &mut self.audio else {
            self.fail("se añadió audio a un archivo sin pista de audio");
            return;
        };
        match u32::try_from(data.len()) {
            Ok(0) => {}
            Ok(size) => s.push(data, Unit { size, pts_us, dur_us, key: true }, 20_000),
            Err(_) => self.fail("paquete de audio demasiado grande"),
        }
    }

    fn fail(&mut self, msg: &str) {
        self.error.get_or_insert_with(|| msg.to_string());
    }

    /// Cierra el archivo. Los bloques devueltos se concatenan en orden.
    pub fn finish(self) -> Result<Vec<Vec<u8>>, String> {
        if let Some(e) = self.error {
            return Err(e);
        }
        let mut tracks = Vec::new();
        let mut stores = Vec::new();
        if let Some((cfg, store)) = self.video.filter(|(_, s)| !s.units.is_empty()) {
            if !store.units[0].key {
                return Err("el primer fotograma de vídeo debe ser clave".into());
            }
            let first = store.pieces.first().map_or(&[][..], |p| &p.data[..store.units[0].size as usize]);
            let entry = video_entry(&cfg, first)?;
            let (timescale, frame) = video_scale(cfg.fps_num, cfg.fps_den);
            let t = video_timing(&store.units, timescale, frame);
            let media = Media::Video { width: cfg.width, height: cfg.height };
            tracks.push(TrackOut { media, entry, timing: t, units: store.units, chunks: Vec::new() });
            stores.push(store.pieces);
        }
        if let Some((cfg, store)) = self.audio.filter(|(_, s)| !s.units.is_empty()) {
            let (entry, timescale, pre_skip) = audio_entry(&cfg)?;
            let (frame, roll) = if cfg.codec == "opus" { (960, -4) } else { (1024, -1) };
            let t = audio_timing(&store.units, timescale, frame, pre_skip);
            tracks.push(TrackOut { media: Media::Audio { roll }, entry, timing: t, units: store.units, chunks: Vec::new() });
            stores.push(store.pieces);
        }
        if tracks.is_empty() {
            return Err("no hay muestras que escribir".into());
        }

        // Intercalado: siempre el trozo pendiente que se decodifica antes.
        let mut queues: Vec<_> = stores.into_iter().map(|s| s.into_iter().peekable()).collect();
        let mut ordered: Vec<Vec<u8>> = Vec::new();
        let mut total = 0u64;
        loop {
            let next = queues
                .iter_mut()
                .enumerate()
                .filter_map(|(i, q)| q.peek().map(|p| (i, tracks[i].timing.start_secs(p.first))))
                .reduce(|a, b| if b.1 < a.1 { b } else { a });
            let Some(piece) = next.and_then(|(i, _)| queues[i].next().map(|p| (i, p))) else { break };
            let (i, p) = piece;
            tracks[i].chunks.push((total, p.count));
            total += p.data.len() as u64;
            ordered.push(p.data);
        }

        let mut out = vec![file_head(&tracks, total)?];
        coalesce(ordered, &mut out);
        Ok(out)
    }
}

/// Agrupa bloques pequeños hasta unos 4 MB; los grandes se mueven sin copiar.
fn coalesce(pieces: Vec<Vec<u8>>, out: &mut Vec<Vec<u8>>) {
    let mut it = pieces.into_iter().peekable();
    while let Some(first) = it.next() {
        if !it.peek().is_some_and(|n| first.len() + n.len() <= CHUNK_BYTES) {
            out.push(first);
            continue;
        }
        let mut buf = first;
        buf.reserve_exact(CHUNK_BYTES - buf.len());
        while let Some(n) = it.next_if(|n| buf.len() + n.len() <= CHUNK_BYTES) {
            buf.extend_from_slice(&n);
        }
        buf.shrink_to_fit();
        out.push(buf);
    }
}

// ---------------------------------------------------------------------------
// Tiempos

/// Tiempos de una pista en su propia escala. El medio empieza en `dts` 0.
#[derive(Debug)]
struct Timing {
    timescale: u32,
    dts: Vec<i64>,
    /// `pts - dts`, siempre >= 0.
    cts: Vec<u32>,
    last_dur: u32,
    /// Instante de presentación (en ticks, puede ser negativo) del `dts` 0.
    origin: i64,
    /// Silencio o vacío antes de la primera muestra.
    empty: i64,
    /// Comienzo de la presentación dentro del medio, y su duración.
    media_time: i64,
    shown: i64,
}

impl Timing {
    fn start_secs(&self, sample: usize) -> f64 {
        let d = self.dts.get(sample).copied().unwrap_or(0);
        (d + self.origin) as f64 / f64::from(self.timescale)
    }
    fn media_dur(&self) -> i64 {
        self.dts.last().copied().unwrap_or(0) + i64::from(self.last_dur)
    }
}

/// Escala de tiempo y ticks por fotograma, exactos para cualquier cadencia
/// racional (30000/1001 → 30000 y 1001). Con al menos 10000 ticks por segundo,
/// el error de los microsegundos nunca alcanza medio tick.
fn video_scale(num: u32, den: u32) -> (u32, u32) {
    let mut k = 1;
    while num.saturating_mul(k) < 10_000 {
        k *= 10;
    }
    match den.checked_mul(k) {
        Some(frame) => (num.saturating_mul(k), frame),
        None => (num, den),
    }
}

fn ticks(us: i64, timescale: u32) -> i64 {
    let v = (i128::from(us) * i128::from(timescale) + 500_000).div_euclid(1_000_000);
    // Tope muy por encima de cualquier duración real, para operar sin desbordar.
    v.clamp(-(1 << 50), 1 << 50) as i64
}

/// Ajusta a la rejilla de fotogramas los valores desviados solo por redondeo.
fn snap(t: i64, frame: u32, timescale: u32) -> i64 {
    let f = i64::from(frame);
    let near = (t + f / 2).div_euclid(f) * f;
    let tolerance = (i64::from(timescale) * 2 / 1_000_000).max(1);
    if f > 4 * tolerance && (near - t).abs() <= tolerance { near } else { t }
}

fn to_u32(v: i64) -> u32 {
    v.clamp(0, i64::from(u32::MAX)) as u32
}

fn video_timing(units: &[Unit], timescale: u32, frame: u32) -> Timing {
    let tick = |us| snap(ticks(us, timescale), frame, timescale);
    let pts: Vec<i64> = units.iter().map(|u| tick(u.pts_us)).collect();
    // Los dts son los pts ordenados, retrasados lo justo para que ninguna
    // muestra se presente antes de decodificarse.
    let mut dts = pts.clone();
    dts.sort_unstable();
    for i in 1..dts.len() {
        dts[i] = dts[i].max(dts[i - 1] + 1);
    }
    let delay = dts.iter().zip(&pts).map(|(d, p)| d - p).max().unwrap_or(0).max(0);
    let origin = dts.first().copied().unwrap_or(0) - delay;
    let last = units.len().saturating_sub(1);
    let durs = |i: usize| match units.get(i) {
        Some(u) if u.dur_us > 0 => tick(u.dur_us).max(1),
        _ => i64::from(frame.max(1)),
    };
    let first_pts = pts.iter().copied().min().unwrap_or(0);
    let end = pts.iter().enumerate().map(|(i, p)| p + durs(i)).max().unwrap_or(0);
    let cts = pts.iter().zip(&dts).map(|(p, d)| to_u32(p - (d - delay))).collect();
    let first_dts = dts.first().copied().unwrap_or(0);
    dts.iter_mut().for_each(|d| *d -= first_dts);
    Timing {
        timescale,
        dts,
        cts,
        last_dur: to_u32(durs(last)),
        origin,
        empty: first_pts.max(0),
        media_time: first_pts.max(0) - origin,
        shown: (end - first_pts.max(0)).max(0),
    }
}

fn audio_timing(units: &[Unit], timescale: u32, frame: u32, pre_skip: u32) -> Timing {
    // Las desviaciones de menos de 1 ms respecto a la continuidad son redondeo;
    // las mayores son huecos reales y se conservan.
    let slack = i64::from(timescale) / 1000;
    let mut dts: Vec<i64> = Vec::with_capacity(units.len());
    let mut expected: Option<i64> = None;
    let mut last_dur = i64::from(frame);
    for (i, u) in units.iter().enumerate() {
        let mut t = ticks(u.pts_us, timescale);
        if let Some(e) = expected {
            if (t - e).abs() <= slack {
                t = e;
            }
        }
        if let Some(&prev) = dts.last() {
            t = t.max(prev + 1);
        }
        let dur = match units.get(i + 1) {
            _ if u.dur_us > 0 => ticks(u.dur_us, timescale),
            // Sin duración declarada se deduce del paquete siguiente.
            Some(n) => ticks(n.pts_us, timescale) - t,
            None => last_dur,
        };
        last_dur = dur.max(1);
        expected = Some(t + last_dur);
        dts.push(t);
    }
    let origin = dts.first().copied().unwrap_or(0);
    dts.iter_mut().for_each(|d| *d -= origin);
    // Si los tiempos ya son negativos, el cebado está descontado en ellos.
    let trim = if origin < 0 { -origin } else { i64::from(pre_skip) };
    let media = dts.last().copied().unwrap_or(0) + last_dur;
    Timing {
        timescale,
        cts: vec![0; dts.len()],
        dts,
        last_dur: to_u32(last_dur),
        origin,
        empty: origin.max(0),
        media_time: trim,
        shown: (media - trim).max(0),
    }
}

// ---------------------------------------------------------------------------
// Cajas

fn w16(o: &mut Vec<u8>, v: u16) {
    o.extend_from_slice(&v.to_be_bytes());
}
fn w32(o: &mut Vec<u8>, v: u32) {
    o.extend_from_slice(&v.to_be_bytes());
}
fn w64(o: &mut Vec<u8>, v: u64) {
    o.extend_from_slice(&v.to_be_bytes());
}
fn zeros(o: &mut Vec<u8>, n: usize) {
    o.resize(o.len() + n, 0);
}

/// Escribe una caja y rellena su tamaño al terminar el contenido.
fn bx(o: &mut Vec<u8>, kind: &[u8; 4], body: impl FnOnce(&mut Vec<u8>)) {
    let at = o.len();
    w32(o, 0);
    o.extend_from_slice(kind);
    body(o);
    let size = ((o.len() - at) as u32).to_be_bytes();
    o[at..at + 4].copy_from_slice(&size);
}

/// Caja con versión y flags.
fn fbx(o: &mut Vec<u8>, kind: &[u8; 4], version: u8, flags: u32, body: impl FnOnce(&mut Vec<u8>)) {
    bx(o, kind, |o| {
        w32(o, u32::from(version) << 24 | flags);
        body(o);
    });
}

/// Tabla con contador delante.
fn table(o: &mut Vec<u8>, kind: &[u8; 4], rows: &[Vec<u32>]) {
    fbx(o, kind, 0, 0, |o| {
        w32(o, rows.len() as u32);
        rows.iter().flatten().for_each(|&v| w32(o, v));
    });
}

/// Agrupa valores consecutivos iguales en pares (repeticiones, valor).
fn runs(values: impl Iterator<Item = u32>) -> Vec<Vec<u32>> {
    let mut out: Vec<Vec<u32>> = Vec::new();
    for v in values {
        match out.last_mut() {
            Some(r) if r[1] == v => r[0] += 1,
            _ => out.push(vec![1, v]),
        }
    }
    out
}

const MATRIX: [u32; 9] = [0x1_0000, 0, 0, 0, 0x1_0000, 0, 0, 0, 0x4000_0000];

#[derive(Debug, Clone, Copy)]
enum Media {
    Video { width: u32, height: u32 },
    Audio { roll: i16 },
}

#[derive(Debug)]
struct TrackOut {
    media: Media,
    /// Entrada de `stsd` ya serializada.
    entry: Vec<u8>,
    timing: Timing,
    units: Vec<Unit>,
    /// Posición relativa dentro de `mdat` y número de muestras de cada trozo.
    chunks: Vec<(u64, u32)>,
}

/// `ftyp`, `moov` y cabecera de `mdat`, para `total` bytes de medio.
fn file_head(tracks: &[TrackOut], total: u64) -> Result<Vec<u8>, String> {
    let mut head = Vec::new();
    bx(&mut head, b"ftyp", |o| o.extend_from_slice(b"isom\0\0\x02\0isomiso2iso6mp41"));
    let ftyp = head.len() as u64;
    // El tamaño de moov no depende del valor de las posiciones, solo de su ancho.
    let mut size = moov(tracks, 0, false).len() as u64;
    let big_mdat = total + 8 > u64::from(u32::MAX);
    let mdat_head = if big_mdat { 16 } else { 8 };
    let wide = ftyp + size + mdat_head + total > u64::from(u32::MAX);
    if wide {
        size = moov(tracks, 0, true).len() as u64;
    }
    if size > u64::from(u32::MAX) {
        return Err("el índice del archivo es demasiado grande".into());
    }
    head.append(&mut moov(tracks, ftyp + size + mdat_head, wide));
    if big_mdat {
        w32(&mut head, 1);
        head.extend_from_slice(b"mdat");
        w64(&mut head, total + 16);
    } else {
        w32(&mut head, (total + 8) as u32);
        head.extend_from_slice(b"mdat");
    }
    Ok(head)
}

fn moov(tracks: &[TrackOut], base: u64, wide: bool) -> Vec<u8> {
    let scale = tracks.first().map_or(1000, |t| t.timing.timescale);
    // Conversión a la escala de la película, redondeando.
    let conv = |v: i64, t: &Timing| -> u64 {
        let ts = i128::from(t.timescale);
        ((i128::from(v) * i128::from(scale) + ts / 2) / ts).max(0) as u64
    };
    let durs: Vec<u64> = tracks
        .iter()
        .map(|t| conv(t.timing.empty, &t.timing) + conv(t.timing.shown, &t.timing))
        .collect();
    let mut o = Vec::new();
    bx(&mut o, b"moov", |o| {
        let d = durs.iter().copied().max().unwrap_or(0);
        timed_header(o, b"mvhd", 0, d, |o| w32(o, scale), |o| {
            w32(o, 0x1_0000);
            w16(o, 0x100);
            zeros(o, 10);
            MATRIX.iter().for_each(|&v| w32(o, v));
            zeros(o, 24);
            w32(o, tracks.len() as u32 + 1);
        });
        for (i, t) in tracks.iter().enumerate() {
            let edits = [conv(t.timing.empty, &t.timing), conv(t.timing.shown, &t.timing)];
            trak(o, t, i as u32 + 1, durs[i], edits, base, wide);
        }
    });
    o
}

/// `mvhd`, `tkhd` y `mdhd` comparten fechas y duración de 32 o 64 bits.
fn timed_header(
    o: &mut Vec<u8>,
    kind: &[u8; 4],
    flags: u32,
    dur: u64,
    middle: impl FnOnce(&mut Vec<u8>),
    rest: impl FnOnce(&mut Vec<u8>),
) {
    let v1 = dur >= u64::from(u32::MAX);
    fbx(o, kind, u8::from(v1), flags, |o| {
        zeros(o, if v1 { 16 } else { 8 });
        middle(o);
        if v1 { w64(o, dur) } else { w32(o, dur as u32) }
        rest(o);
    });
}

fn trak(o: &mut Vec<u8>, t: &TrackOut, id: u32, dur: u64, edits: [u64; 2], base: u64, wide: bool) {
    let tm = &t.timing;
    bx(o, b"trak", |o| {
        timed_header(
            o,
            b"tkhd",
            3,
            dur,
            |o| {
                w32(o, id);
                w32(o, 0);
            },
            |o| {
                zeros(o, 10);
                let (w, h, vol) = match t.media {
                    Media::Video { width, height } => (width, height, 0),
                    Media::Audio { .. } => (0, 0, 0x100),
                };
                w16(o, vol);
                w16(o, 0);
                MATRIX.iter().for_each(|&v| w32(o, v));
                w32(o, w << 16);
                w32(o, h << 16);
            },
        );
        if tm.empty > 0 || tm.media_time > 0 || tm.shown != tm.media_dur() {
            bx(o, b"edts", |o| elst(o, tm.media_time, edits));
        }
        bx(o, b"mdia", |o| {
            timed_header(o, b"mdhd", 0, tm.media_dur() as u64, |o| w32(o, tm.timescale), |o| {
                w16(o, 0x55c4); // idioma: sin determinar
                w16(o, 0);
            });
            let (handler, name): (_, &[u8]) = match t.media {
                Media::Video { .. } => (b"vide", b"Vaiven Video\0"),
                Media::Audio { .. } => (b"soun", b"Vaiven Audio\0"),
            };
            fbx(o, b"hdlr", 0, 0, |o| {
                w32(o, 0);
                o.extend_from_slice(handler);
                zeros(o, 12);
                o.extend_from_slice(name);
            });
            bx(o, b"minf", |o| {
                match t.media {
                    Media::Video { .. } => fbx(o, b"vmhd", 0, 1, |o| zeros(o, 8)),
                    Media::Audio { .. } => fbx(o, b"smhd", 0, 0, |o| zeros(o, 4)),
                }
                bx(o, b"dinf", |o| {
                    fbx(o, b"dref", 0, 0, |o| {
                        w32(o, 1);
                        fbx(o, b"url ", 0, 1, |_| {});
                    });
                });
                bx(o, b"stbl", |o| stbl(o, t, base, wide));
            });
        });
    });
}

fn elst(o: &mut Vec<u8>, media_time: i64, [empty, shown]: [u64; 2]) {
    let max = i32::MAX as u64;
    let v1 = empty > max || shown > max || media_time > max as i64;
    let rows = [(empty, -1), (shown, media_time)];
    let rows = if empty > 0 { &rows[..] } else { &rows[1..] };
    fbx(o, b"elst", u8::from(v1), 0, |o| {
        w32(o, rows.len() as u32);
        for &(dur, media) in rows {
            if v1 {
                w64(o, dur);
                w64(o, media as u64);
            } else {
                w32(o, dur as u32);
                w32(o, media as u32);
            }
            w32(o, 0x1_0000);
        }
    });
}

fn stbl(o: &mut Vec<u8>, t: &TrackOut, base: u64, wide: bool) {
    let tm = &t.timing;
    fbx(o, b"stsd", 0, 0, |o| {
        w32(o, 1);
        o.extend_from_slice(&t.entry);
    });
    let deltas = tm.dts.windows(2).map(|w| to_u32(w[1] - w[0])).chain([tm.last_dur]);
    table(o, b"stts", &runs(deltas));
    if tm.cts.iter().any(|&c| c != 0) {
        table(o, b"ctts", &runs(tm.cts.iter().copied()));
    }
    if t.units.iter().any(|u| !u.key) {
        let keys: Vec<Vec<u32>> = t
            .units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.key)
            .map(|(i, _)| vec![i as u32 + 1])
            .collect();
        table(o, b"stss", &keys);
    }
    let mut stsc: Vec<Vec<u32>> = Vec::new();
    for (i, &(_, n)) in t.chunks.iter().enumerate() {
        if stsc.last().is_none_or(|r| r[1] != n) {
            stsc.push(vec![i as u32 + 1, n, 1]);
        }
    }
    table(o, b"stsc", &stsc);
    let first = t.units.first().map_or(0, |u| u.size);
    let uniform = t.units.iter().all(|u| u.size == first);
    fbx(o, b"stsz", 0, 0, |o| {
        w32(o, if uniform { first } else { 0 });
        w32(o, t.units.len() as u32);
        if !uniform {
            t.units.iter().for_each(|u| w32(o, u.size));
        }
    });
    fbx(o, if wide { b"co64" } else { b"stco" }, 0, 0, |o| {
        w32(o, t.chunks.len() as u32);
        for &(rel, _) in &t.chunks {
            if wide { w64(o, base + rel) } else { w32(o, (base + rel) as u32) }
        }
    });
    // Paquetes previos que hay que decodificar al saltar en el audio.
    if let Media::Audio { roll } = t.media {
        fbx(o, b"sgpd", 1, 0, |o| {
            o.extend_from_slice(b"roll");
            w32(o, 2);
            w32(o, 1);
            w16(o, roll as u16);
        });
        fbx(o, b"sbgp", 0, 0, |o| {
            o.extend_from_slice(b"roll");
            w32(o, 1);
            w32(o, t.units.len() as u32);
            w32(o, 1);
        });
    }
}

fn video_entry(c: &VideoCfg, first: &[u8]) -> Result<Vec<u8>, String> {
    let (Ok(w @ 1..), Ok(h @ 1..)) = (u16::try_from(c.width), u16::try_from(c.height)) else {
        return Err(format!("tamaño de vídeo no válido: {}x{}", c.width, c.height));
    };
    let need = |name: &str| {
        if c.description.len() < 7 {
            Err(format!("falta la configuración {name} del codificador de vídeo"))
        } else {
            Ok(c.description.clone())
        }
    };
    let (kind, cfg_box, cfg) = match c.codec.get(..4).unwrap_or(&c.codec) {
        "avc1" | "avc3" => {
            let d = need("avcC")?;
            if d[0] != 1 {
                return Err("la configuración H.264 no está en formato avcC".into());
            }
            (if c.codec.starts_with("avc3") { b"avc3" } else { b"avc1" }, b"avcC", d)
        }
        "hvc1" => (b"hvc1", b"hvcC", need("hvcC")?),
        "hev1" => (b"hev1", b"hvcC", need("hvcC")?),
        "vp09" => (b"vp09", b"vpcC", vpcc(&c.codec, &c.description)?),
        "av01" => (b"av01", b"av1C", av1c(&c.codec, &c.description, first)?),
        _ => return Err(format!("códec de vídeo no soportado en MP4: {}", c.codec)),
    };
    let mut o = Vec::new();
    bx(&mut o, kind, |o| {
        zeros(o, 6);
        w16(o, 1);
        zeros(o, 16);
        w16(o, w);
        w16(o, h);
        w32(o, 0x48_0000); // 72 ppp
        w32(o, 0x48_0000);
        w32(o, 0);
        w16(o, 1);
        zeros(o, 32);
        w16(o, 24);
        w16(o, 0xffff);
        bx(o, cfg_box, |o| o.extend_from_slice(&cfg));
        bx(o, b"colr", |o| {
            o.extend_from_slice(b"nclx");
            [1, 1, 1].iter().for_each(|&v| w16(o, v)); // BT.709
            o.push(0); // rango limitado
        });
        bx(o, b"pasp", |o| {
            w32(o, 1);
            w32(o, 1);
        });
    });
    Ok(o)
}

/// Campo numérico `i` de una cadena de códec separada por puntos.
fn field(codec: &str, i: usize, default: u8) -> Result<u8, String> {
    match codec.split('.').nth(i) {
        None => Ok(default),
        Some(s) => s.parse().map_err(|_| format!("cadena de códec no válida: {codec}")),
    }
}

/// `vpcC` (con versión y flags) a partir de la cadena `vp09.PP.LL.DD…`.
fn vpcc(codec: &str, desc: &[u8]) -> Result<Vec<u8>, String> {
    if desc.len() >= 12 && desc.starts_with(&[1, 0, 0, 0]) {
        return Ok(desc.to_vec());
    }
    if desc.len() == 8 {
        return Ok([&[1, 0, 0, 0], desc].concat());
    }
    let f = |i, d| field(codec, i, d);
    let bits = f(3, 8)? << 4 | (f(4, 1)? & 7) << 1 | f(8, 0)? & 1;
    Ok(vec![1, 0, 0, 0, f(1, 0)?, f(2, 31)?, bits, f(5, 1)?, f(6, 1)?, f(7, 1)?, 0, 0])
}

/// `av1C` a partir de la cadena `av01.P.LLT.DD[.M.CCC…]`, incluyendo la cabecera
/// de secuencia del primer fotograma si se encuentra.
fn av1c(codec: &str, desc: &[u8], first: &[u8]) -> Result<Vec<u8>, String> {
    if desc.len() >= 4 && desc[0] == 0x81 {
        return Ok(desc.to_vec());
    }
    let bad = || format!("cadena de códec no válida: {codec}");
    let profile = field(codec, 1, 0)?;
    let level_tier = codec.split('.').nth(2).unwrap_or("08M");
    let high = level_tier.ends_with('H');
    let level: u8 = level_tier.trim_end_matches(['M', 'H']).parse().map_err(|_| bad())?;
    let depth = field(codec, 3, 8)?;
    let mono = field(codec, 4, 0)?;
    // Submuestreo «xyp»: 110 es 4:2:0, 100 es 4:2:2 y 000 es 4:4:4.
    let sub = field(codec, 5, match profile { 1 => 0, 2 if depth < 12 => 100, _ => 110 })?;
    let mut c = vec![
        0x81,
        profile << 5 | level & 31,
        u8::from(high) << 7
            | u8::from(depth > 8) << 6
            | u8::from(depth == 12) << 5
            | (mono & 1) << 4
            | u8::from(sub >= 100) << 3
            | u8::from(sub / 10 % 10 == 1) << 2
            | (sub % 10) & 3,
        0,
    ];
    if let Some(seq) = av1_sequence_header(first) {
        c.extend_from_slice(seq);
    }
    Ok(c)
}

/// Busca la OBU de cabecera de secuencia (tipo 1) y la devuelve completa.
fn av1_sequence_header(mut d: &[u8]) -> Option<&[u8]> {
    loop {
        let h = *d.first()?;
        let mut at = 1 + usize::from(h >> 2 & 1);
        if h & 2 == 0 {
            return None; // sin campo de tamaño no se puede delimitar
        }
        let (mut size, mut shift) = (0usize, 0);
        loop {
            let b = *d.get(at)?;
            at += 1;
            size |= usize::from(b & 0x7f) << shift;
            shift += 7;
            if b & 0x80 == 0 {
                break;
            }
            if shift > 21 {
                return None;
            }
        }
        let end = at.checked_add(size)?;
        let obu = d.get(..end)?;
        if h >> 3 & 15 == 1 {
            return Some(obu);
        }
        d = &d[end..];
    }
}

/// Entrada de `stsd`, escala de tiempo y muestras iniciales que descartar.
fn audio_entry(c: &AudioCfg) -> Result<(Vec<u8>, u32, u32), String> {
    let channels = match u16::try_from(c.channels) {
        Ok(n @ 1..=255) => n,
        _ => return Err(format!("número de canales no válido: {}", c.channels)),
    };
    if c.sample_rate == 0 {
        return Err("frecuencia de muestreo nula".into());
    }
    let opus = c.codec == "opus";
    let rate = if opus { 48000 } else { c.sample_rate };
    let (kind, cfg_box, cfg, pre_skip) = if opus {
        let (d, skip) = dops(c)?;
        (b"Opus", b"dOps", d, skip)
    } else if c.codec == "mp3" {
        (b"mp4a", b"esds", esds(0x6b, &[]), 0)
    } else if let Some(aot) = c.codec.strip_prefix("mp4a.40.") {
        let aot = aot.parse().map_err(|_| format!("cadena de códec no válida: {}", c.codec))?;
        let asc = if c.description.is_empty() {
            aac::make_asc(aot, c.sample_rate, c.channels)
        } else {
            c.description.clone()
        };
        (b"mp4a", b"esds", esds(0x40, &asc), 0)
    } else {
        return Err(format!("códec de audio no soportado en MP4: {}", c.codec));
    };
    let mut o = Vec::new();
    bx(&mut o, kind, |o| {
        zeros(o, 6);
        w16(o, 1);
        zeros(o, 8);
        w16(o, channels);
        w16(o, 16);
        w32(o, 0);
        // El campo es de 16 bits; por encima manda la configuración del códec.
        w32(o, if rate > 0xffff { 0 } else { rate << 16 });
        bx(o, cfg_box, |o| o.extend_from_slice(&cfg));
    });
    Ok((o, rate, pre_skip))
}

/// `OpusHead` (little-endian) → contenido de `dOps` (big-endian) y pre-skip.
fn dops(c: &AudioCfg) -> Result<(Vec<u8>, u32), String> {
    let h = &c.description;
    let mut o = vec![0u8];
    if h.starts_with(b"OpusHead") {
        let bad = || "cabecera OpusHead truncada".to_string();
        let ch = *h.get(9).ok_or_else(bad)?;
        let skip = le16(h, 10).ok_or_else(bad)?;
        let rate = le32(h, 12).ok_or_else(bad)?;
        let gain = le16(h, 16).ok_or_else(bad)?;
        let family = *h.get(18).ok_or_else(bad)?;
        o.push(ch);
        w16(&mut o, skip);
        w32(&mut o, rate);
        w16(&mut o, gain);
        o.push(family);
        if family != 0 {
            o.extend_from_slice(h.get(19..21 + usize::from(ch)).ok_or_else(bad)?);
        }
        return Ok((o, u32::from(skip)));
    }
    // También se admite un `dOps` ya formado.
    if h.len() >= 11 && h[0] == 0 && be32(h, 4).is_some() {
        return Ok((h.clone(), be16(h, 2).map_or(0, u32::from)));
    }
    if c.channels > 2 {
        return Err("Opus multicanal requiere la cabecera OpusHead del codificador".into());
    }
    o.push(c.channels as u8);
    w16(&mut o, OPUS_PRE_SKIP);
    w32(&mut o, c.sample_rate);
    w16(&mut o, 0);
    o.push(0);
    Ok((o, u32::from(OPUS_PRE_SKIP)))
}

/// Descriptores MPEG-4 con versión y flags delante.
fn esds(oti: u8, asc: &[u8]) -> Vec<u8> {
    let desc = |tag: u8, body: &[u8]| {
        let n = body.len();
        let len = [(n >> 21) as u8 | 0x80, (n >> 14) as u8 | 0x80, (n >> 7) as u8 | 0x80, n as u8 & 0x7f];
        [&[tag], &len[..], body].concat()
    };
    let mut cfg = vec![oti, 0x15];
    zeros(&mut cfg, 11); // tamaño de búfer y tasas: sin declarar
    if !asc.is_empty() {
        cfg.extend(desc(5, asc));
    }
    let es = [&[0, 1, 0], &desc(4, &cfg)[..], &desc(6, &[2])].concat();
    [&[0; 4], &desc(3, &es)[..]].concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytes::{be64, find};
    use crate::mp4demux::{parse_moov, TrackKind};

    fn vcfg(codec: &str, num: u32, den: u32) -> VideoCfg {
        VideoCfg { codec: codec.into(), width: 320, height: 180, fps_num: num, fps_den: den, description: vec![1, 0x64, 0, 31, 255, 0xe1, 0] }
    }
    fn acfg(codec: &str) -> AudioCfg {
        AudioCfg { codec: codec.into(), sample_rate: 48000, channels: 2, description: vec![] }
    }
    fn demux(file: &[Vec<u8>]) -> (crate::mp4demux::Movie, Vec<u8>) {
        let all = file.concat();
        (parse_moov(&all[find_moov(&all)..]).unwrap(), all)
    }
    fn find_moov(all: &[u8]) -> usize {
        all.windows(4).position(|w| w == b"moov").unwrap() - 4
    }

    #[test]
    fn escalas_exactas() {
        for (n, d, want) in [(30000, 1001, (30000, 1001)), (24000, 1001, (24000, 1001)), (30, 1, (30000, 1000)), (60, 1, (60000, 1000)), (12, 1, (12000, 1000)), (2997, 100, (29970, 1000))] {
            assert_eq!(video_scale(n, d), want);
        }
        video_scale(1, u32::MAX);
        video_scale(u32::MAX, u32::MAX);
    }

    #[test]
    fn fotogramas_b_y_cadencia_ntsc() {
        let mut m = Muxer::new(Some(vcfg("avc1.64001F", 30000, 1001)), None);
        // Orden de decodificación I P B B P B B, truncando a microsegundos.
        let order = [0i64, 3, 1, 2, 6, 4, 5];
        for (i, n) in order.iter().enumerate() {
            m.add_video(&[i as u8; 5], n * 1_001_000_000 / 30000, 33366, i == 0);
        }
        let (mv, all) = demux(&m.finish().unwrap());
        let t = &mv.tracks[0];
        let frame = |n: i64| (n * 1_001_000_000 + 15000).div_euclid(30000);
        for (i, s) in t.samples.iter().enumerate() {
            assert_eq!(s.pts_us, frame(order[i]));
            assert_eq!(s.dts_us, frame(i as i64 - 1));
            assert_eq!(s.key, i == 0);
            assert_eq!(all[s.offset as usize..][..5], [i as u8; 5]);
        }
        assert_eq!(mv.duration_us, frame(7));
        // La rejilla es exacta: una sola entrada en stts.
        let stts = all.windows(4).position(|w| w == b"stts").unwrap();
        assert_eq!(all[stts + 8..stts + 20], [0, 0, 0, 1, 0, 0, 0, 7, 0, 0, 3, 233]);
    }

    #[test]
    fn intercala_y_trocea() {
        let mut m = Muxer::new(Some(vcfg("avc1.64001F", 30, 1)), Some(acfg("mp4a.40.2")));
        // Todo el vídeo antes que el audio, y sin duraciones declaradas.
        for i in 0..90i64 {
            m.add_video(&vec![1; 150_000], i * 1_000_000 / 30, 0, i % 30 == 0);
        }
        for i in 0..141i64 {
            m.add_audio(&[2; 100 ], i * 1024 * 1_000_000 / 48000, 0);
        }
        let file = m.finish().unwrap();
        assert!(file.iter().all(|c| c.len() <= CHUNK_BYTES + 150_000));
        let (mv, all) = demux(&file);
        for t in &mv.tracks {
            let v = if t.kind == TrackKind::Video { 1 } else { 2 };
            for s in &t.samples {
                assert!(all[s.offset as usize..][..s.size as usize].iter().all(|&b| b == v));
            }
        }
        // Muestras contemporáneas quedan cerca dentro del archivo.
        let (v, a) = (&mv.tracks[0].samples, &mv.tracks[1].samples);
        assert_eq!((v.len(), a.len()), (90, 141));
        assert!(a[70].offset > v[30].offset && a[70].offset < v[60].offset);
        assert_eq!(a[140].pts_us, 140 * 1024 * 1_000_000 / 48000 + 1);
    }

    #[test]
    fn opus_recorta_el_cebado() {
        let run = |first: i64| {
            let mut m = Muxer::new(None, Some(acfg("opus")));
            for i in 0..50 {
                m.add_audio(&[9; 20], first + i * 20_000, 20_000);
            }
            demux(&m.finish().unwrap()).0
        };
        let m = run(0);
        assert_eq!(m.tracks[0].samples[0].pts_us, -6500);
        assert_eq!(m.duration_us, 993_500);
        assert_eq!(&m.tracks[0].description[..12], b"OpusHead\x01\x02\x38\x01");
        // Cebado ya expresado con tiempos negativos.
        assert_eq!(run(-6500).tracks[0].samples[0].pts_us, -6500);
        // Comienzo tardío: edición vacía.
        let m = run(1_000_000);
        assert_eq!(m.tracks[0].samples[0].pts_us, 993_500);
        assert_eq!(m.duration_us, 1_993_500);
    }

    #[test]
    fn posiciones_de_64_bits() {
        let units = vec![Unit { size: 9, pts_us: 0, dur_us: 33333, key: true }];
        let t = TrackOut {
            media: Media::Video { width: 2, height: 2 },
            entry: video_entry(&vcfg("avc1.64001F", 30, 1), &[]).unwrap(),
            timing: video_timing(&units, 30000, 1000),
            units,
            chunks: vec![(5_000_000_000, 1)],
        };
        let head = file_head(&[t], 5_000_000_009).unwrap();
        assert_eq!(be64(&head, head.len() - 8), Some(5_000_000_025));
        let ftyp = be32(&head, 0).unwrap() as usize;
        let m = parse_moov(&head[ftyp..]).unwrap();
        assert_eq!(m.tracks[0].samples[0].offset, head.len() as u64 + 5_000_000_000);
    }

    #[test]
    fn configuraciones_desde_la_cadena() {
        assert_eq!(vpcc("vp09.00.41.08", &[]).unwrap(), [1, 0, 0, 0, 0, 41, 0x82, 1, 1, 1, 0, 0]);
        assert_eq!(vpcc("vp09.02.10.10.01.09.16.09.01", &[]).unwrap(), [1, 0, 0, 0, 2, 10, 0xa3, 9, 16, 9, 0, 0]);
        assert_eq!(av1c("av01.0.04M.08", &[], &[]).unwrap(), [0x81, 4, 0x0c, 0]);
        // Delimitador temporal seguido de la cabecera de secuencia.
        let seq = av1c("av01.0.08H.10", &[], &[0x12, 0, 0x0a, 2, 7, 7, 0x32, 1, 0]).unwrap();
        assert_eq!(seq, [0x81, 8, 0xcc, 0, 0x0a, 2, 7, 7]);
        assert!(av1c("av01.x", &[], &[]).is_err());
        assert!(vpcc("vp09.zz", &[]).is_err());
    }

    #[test]
    fn errores() {
        assert!(Muxer::new(None, None).finish().is_err());
        let mut m = Muxer::new(None, None);
        m.add_video(&[1], 0, 1, true);
        assert!(m.finish().is_err());
        let mk = |c: VideoCfg, key| {
            let mut m = Muxer::new(Some(c), None);
            m.add_video(&[1], 0, 1, key);
            m.finish()
        };
        assert!(mk(vcfg("avc1.64001F", 30, 1), false).is_err());
        assert!(mk(vcfg("avc1.64001F", 30, 1), true).is_ok());
        assert!(mk(VideoCfg { description: vec![], ..vcfg("avc1.64001F", 30, 1) }, true).is_err());
        assert!(mk(VideoCfg { width: 0, ..vcfg("avc1.64001F", 30, 1) }, true).is_err());
        assert!(mk(vcfg("ñandú", 30, 1), true).is_err());
        // Tiempos extremos: sin pánico.
        let mut m = Muxer::new(Some(vcfg("vp09.00.10.08", u32::MAX, 1)), Some(acfg("opus")));
        for p in [i64::MIN, i64::MAX, 0, -1] {
            m.add_video(&[1], p, i64::MAX, true);
            m.add_audio(&[1], p, i64::MAX);
        }
        let _ = m.finish();
    }

    #[test]
    fn estructura_basica() {
        let mut m = Muxer::new(Some(vcfg("avc1.64001F", 25, 1)), None);
        m.add_video(&[1, 2, 3], 0, 40_000, true);
        let all = m.finish().unwrap().concat();
        assert_eq!(&all[4..8], b"ftyp");
        assert_eq!(find(&all, b"mdat"), Some(&[1u8, 2, 3][..]));
        let text = String::from_utf8_lossy(&all).into_owned();
        assert!(text.contains("colrnclx"));
        // Un único fotograma clave a tiempo 0 no necesita estas cajas.
        assert!(!text.contains("edts") && !text.contains("stss") && !text.contains("ctts"));
    }
}
