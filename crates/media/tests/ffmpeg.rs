//! Pruebas de integración contra ffmpeg/ffprobe y el `zipfile` de Python.
//! Si falta la herramienta o el codificador, la prueba se omite.

use std::path::{Path, PathBuf};
use std::process::Command;
use vaiven_media::mp4demux::{parse_moof, parse_moov, top_box, Movie, Track, TrackKind};
use vaiven_media::mp4mux::{AudioCfg, Muxer, VideoCfg};
use vaiven_media::{gif, png, wav, zip};

/// Carpeta temporal que se borra al terminar.
struct Tmp(PathBuf);

impl Tmp {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("vaiven-media-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }
    fn path(&self, f: &str) -> PathBuf {
        self.0.join(f)
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(program: &str, args: &[&str]) -> Option<(bool, Vec<u8>, String)> {
    let o = Command::new(program).args(args).output().ok()?;
    Some((o.status.success(), o.stdout, String::from_utf8_lossy(&o.stderr).into_owned()))
}

fn available() -> bool {
    let ok = ["ffmpeg", "ffprobe"].iter().all(|p| run(p, &["-version"]).is_some_and(|r| r.0));
    if !ok {
        eprintln!("omitida: ffmpeg/ffprobe no disponibles");
    }
    ok
}

fn has_encoder(name: &str) -> bool {
    let list = run("ffmpeg", &["-hide_banner", "-encoders"]).map(|r| r.1).unwrap_or_default();
    let ok = String::from_utf8_lossy(&list).split_whitespace().any(|w| w == name);
    if !ok {
        eprintln!("omitido: falta el codificador {name}");
    }
    ok
}

/// Ejecuta ffmpeg exigiendo éxito y ningún mensaje de error. SVT-AV1 escribe su
/// presentación en la salida de errores sin respetar el nivel de registro.
fn ffmpeg(args: &[&str]) -> Vec<u8> {
    let (ok, out, err) = run("ffmpeg", &[&["-y", "-v", "error", "-nostdin"], args].concat()).unwrap();
    let err: Vec<&str> = err.lines().filter(|l| !l.starts_with("Svt[") && !l.trim().is_empty()).collect();
    assert!(ok && err.is_empty(), "ffmpeg {args:?}:\n{err:?}");
    out
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

const VIDEO: &[&str] = &["-f", "lavfi", "-i", "testsrc2=size=192x108:rate=30000/1001:duration=3"];
const AUDIO: &[&str] = &["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=3"];

/// Lee un archivo como lo hace la aplicación: cabeceras de 16 bytes y solo el
/// contenido de `moov` y `moof`.
fn load(path: &Path) -> (Movie, Vec<u8>) {
    let b = std::fs::read(path).unwrap();
    let (mut at, mut movie) = (0usize, None);
    while at < b.len() {
        let head = &b[at..b.len().min(at + 16)];
        let (kind, _, total) = top_box(head, (b.len() - at) as u64).unwrap();
        let whole = &b[at..at + total as usize];
        match &kind {
            b"moov" => movie = Some(parse_moov(whole).unwrap()),
            b"moof" => parse_moof(movie.as_mut().unwrap(), whole, at as u64).unwrap(),
            _ => {}
        }
        at += total as usize;
    }
    (movie.unwrap(), b)
}

fn track(m: &Movie, kind: TrackKind) -> &Track {
    m.tracks.iter().find(|t| t.kind == kind).unwrap()
}

/// Compara cada muestra con los paquetes que enumera ffprobe.
fn check_packets(path: &Path, t: &Track, stream: &str) {
    let fields = "packet=pts_time,dts_time,size,pos,flags";
    let (ok, out, _) =
        run("ffprobe", &["-v", "error", "-select_streams", stream, "-show_entries", fields, "-of", "compact=p=0", s(path)])
            .unwrap();
    assert!(ok);
    let text = String::from_utf8(out).unwrap();
    let rows: Vec<&str> = text.lines().filter(|l| l.contains("size=")).collect();
    assert_eq!(rows.len(), t.samples.len(), "número de muestras de {stream}");
    for (i, (row, smp)) in rows.iter().zip(&t.samples).enumerate() {
        let get = |k: &str| row.split('|').find_map(|f| f.strip_prefix(k)?.strip_prefix('=')).unwrap();
        let us = |k| (get(k).parse::<f64>().unwrap() * 1e6).round() as i64;
        assert!((us("pts_time") - smp.pts_us).abs() <= 1, "pts {i}: {row} / {smp:?}");
        assert!((us("dts_time") - smp.dts_us).abs() <= 1, "dts {i}: {row} / {smp:?}");
        assert_eq!(get("size").parse::<u32>().unwrap(), smp.size);
        assert_eq!(get("pos").parse::<u64>().unwrap(), smp.offset);
        assert_eq!(get("flags").starts_with('K'), smp.key, "clave {i}: {row}");
    }
}

/// Reconstruye el archivo con [`Muxer`] a partir de las muestras leídas.
fn remux(m: &Movie, bytes: &[u8], fps: (u32, u32), keep_description: bool) -> Vec<u8> {
    let desc = |t: &Track| if keep_description { t.description.clone() } else { vec![] };
    let mut video = None;
    let mut audio = None;
    for t in &m.tracks {
        match t.kind {
            TrackKind::Video => {
                video = Some(VideoCfg {
                    codec: t.codec.clone(),
                    width: t.width,
                    height: t.height,
                    fps_num: fps.0,
                    fps_den: fps.1,
                    description: desc(t),
                })
            }
            TrackKind::Audio => {
                audio = Some(AudioCfg {
                    codec: t.codec.clone(),
                    sample_rate: t.sample_rate,
                    channels: t.channels,
                    description: desc(t),
                })
            }
            TrackKind::Other => {}
        }
    }
    let mut mux = Muxer::new(video, audio);
    for t in &m.tracks {
        for x in &t.samples {
            let d = &bytes[x.offset as usize..][..x.size as usize];
            match t.kind {
                TrackKind::Video => mux.add_video(d, x.pts_us, x.dur_us, x.key),
                _ => mux.add_audio(d, x.pts_us, x.dur_us),
            }
        }
    }
    mux.finish().unwrap().concat()
}

/// Huella de cada fotograma decodificado, con su instante en microsegundos.
fn frames(path: &Path, map: &str) -> Vec<(i64, String)> {
    let args = ["-noautorotate", "-i", s(path), "-map", map, "-fps_mode", "passthrough", "-f", "framemd5", "-"];
    let out = String::from_utf8(ffmpeg(&args)).unwrap();
    let tb = out.lines().find_map(|l| l.strip_prefix("#tb 0: ")).unwrap();
    let (n, d) = tb.split_once('/').unwrap();
    let (n, d): (f64, f64) = (n.parse().unwrap(), d.parse().unwrap());
    out.lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            let f: Vec<&str> = l.split(',').map(str::trim).collect();
            ((f[2].parse::<f64>().unwrap() * n / d * 1e6).round() as i64, f[5].to_string())
        })
        .collect()
}

fn pcm(path: &Path) -> Vec<u8> {
    ffmpeg(&["-i", s(path), "-map", "0:a", "-f", "s16le", "-"])
}

fn duration(path: &Path) -> f64 {
    let (_, out, _) =
        run("ffprobe", &["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", s(path)]).unwrap();
    String::from_utf8(out).unwrap().trim().parse().unwrap()
}

/// Ciclo completo: genera, demultiplexa, compara, remultiplexa y decodifica.
fn round_trip(tmp: &Tmp, name: &str, args: &[&str], keep_description: bool) -> Movie {
    let src = tmp.path(name);
    ffmpeg(&[args, &[s(&src)]].concat());
    let (m, bytes) = load(&src);
    for t in &m.tracks {
        match t.kind {
            TrackKind::Video => check_packets(&src, t, "v:0"),
            TrackKind::Audio => check_packets(&src, t, "a:0"),
            TrackKind::Other => {}
        }
    }
    // En los fragmentados ffprobe cuenta entero el último paquete de audio, que
    // el archivo declara más corto.
    let slack = if args.iter().any(|a| a.contains("dash")) { 0.025 } else { 0.002 };
    assert!((m.duration_us as f64 / 1e6 - duration(&src)).abs() < slack, "duración de {name}: {}", m.duration_us);

    let dst = tmp.path(&format!("re-{name}.mp4"));
    std::fs::write(&dst, remux(&m, &bytes, (30000, 1001), keep_description)).unwrap();
    let (m2, _) = load(&dst);
    for t in &m2.tracks {
        let kind = if t.kind == TrackKind::Video { "v:0" } else { "a:0" };
        check_packets(&dst, t, kind);
        let old = track(&m, t.kind);
        assert_eq!(t.codec, old.codec);
        assert_eq!(t.samples.len(), old.samples.len());
        for (a, b) in t.samples.iter().zip(&old.samples) {
            assert!((a.pts_us - b.pts_us).abs() <= 2 && (a.size, a.key) == (b.size, b.key), "{a:?} / {b:?}");
        }
    }
    if m.tracks.iter().any(|t| t.kind == TrackKind::Video) {
        let (a, b) = (frames(&src, "0:v"), frames(&dst, "0:v"));
        assert_eq!(a.len(), b.len(), "fotogramas de {name}");
        for (x, y) in a.iter().zip(&b) {
            assert!(x.1 == y.1 && (x.0 - y.0).abs() <= 50, "{name}: {x:?} / {y:?}");
        }
    }
    if m.tracks.iter().any(|t| t.kind == TrackKind::Audio) {
        // Solo puede variar el relleno final, que el archivo original recorta.
        let (a, b) = (pcm(&src), pcm(&dst));
        assert!(!a.is_empty() && b.len() >= a.len() && b.len() - a.len() < 2048 * 4, "{} / {}", a.len(), b.len());
        assert!(a[..] == b[..a.len()], "audio de {name}");
    }
    assert!((duration(&src) - duration(&dst)).abs() < 0.03, "{} / {}", duration(&src), duration(&dst));
    m
}

const H264: &[&str] = &["-c:v", "libx264", "-preset", "veryfast", "-bf", "3", "-g", "30", "-pix_fmt", "yuv420p"];
const AAC: &[&str] = &["-c:a", "aac", "-ac", "2"];

#[test]
fn h264_con_fotogramas_b() {
    if !available() || !has_encoder("libx264") {
        return;
    }
    let t = Tmp::new("h264");
    let m = round_trip(&t, "a.mp4", &[VIDEO, AUDIO, H264, AAC].concat(), true);
    let (v, a) = (track(&m, TrackKind::Video), track(&m, TrackKind::Audio));
    assert!(v.codec.starts_with("avc1.64"));
    assert_eq!((v.width, v.height, v.rotation, v.samples.len()), (192, 108, 0, 90));
    assert_eq!((a.codec.as_str(), a.sample_rate, a.channels), ("mp4a.40.2", 48000, 2));
    assert!(v.samples.iter().any(|x| x.pts_us != x.dts_us));
    assert_eq!(v.samples.iter().map(|x| x.pts_us).min(), Some(0));
    round_trip(&t, "fast.mp4", &[VIDEO, AUDIO, H264, AAC, &["-movflags", "+faststart"]].concat(), true);
    round_trip(&t, "a.mov", &[VIDEO, AUDIO, H264, AAC].concat(), true);
    // Vídeo que empieza más tarde que el audio: edición vacía.
    let late = ["-itsoffset", "0.5"];
    round_trip(&t, "late.mp4", &[&late, VIDEO, AUDIO, H264, AAC].concat(), true);
    // Sin la configuración del codificador de audio se sintetiza.
    let only = round_trip(&t, "audio.m4a", &[AUDIO, AAC].concat(), false);
    assert_eq!(only.tracks.len(), 1);
}

#[test]
fn fragmentado() {
    if !available() || !has_encoder("libx264") {
        return;
    }
    let t = Tmp::new("frag");
    for (i, flags) in [
        "+frag_keyframe+empty_moov",
        "+frag_keyframe+empty_moov+default_base_moof",
        "+frag_keyframe",
        "+frag_keyframe+empty_moov+separate_moof+omit_tfhd_offset",
        "+dash+delay_moov",
    ]
    .iter()
    .enumerate()
    {
        let m = round_trip(&t, &format!("{i}.mp4"), &[VIDEO, AUDIO, H264, AAC, &["-movflags", flags]].concat(), true);
        assert_eq!(track(&m, TrackKind::Video).samples.len(), 90);
    }
}

#[test]
fn rotado() {
    if !available() || !has_encoder("libx264") {
        return;
    }
    let t = Tmp::new("rot");
    let src = t.path("r0.mp4");
    ffmpeg(&[VIDEO, H264, &[s(&src)]].concat());
    // ffmpeg expresa el giro en sentido antihorario.
    for (ccw, want) in [("0", 0), ("-90", 90), ("180", 180), ("90", 270)] {
        let p = t.path(&format!("r{want}-.mp4"));
        ffmpeg(&["-display_rotation", ccw, "-i", s(&src), "-c", "copy", s(&p)]);
        let v = load(&p).0;
        let v = track(&v, TrackKind::Video);
        assert_eq!((v.rotation, v.width, v.height), (want, 192, 108), "giro {ccw}");
    }
}

#[test]
fn otros_codecs() {
    if !available() {
        return;
    }
    let t = Tmp::new("codecs");
    let codec = |name: &str, out: &str, enc: &str, args: &[&str], keep: bool| {
        has_encoder(enc).then(|| {
            let m = round_trip(&t, out, &[VIDEO, &["-c:v", enc, "-pix_fmt", "yuv420p"], args].concat(), keep);
            let c = m.tracks[0].codec.clone();
            assert!(c.starts_with(name), "{c}");
            // ffprobe debe reconocer el mismo perfil en el archivo escrito.
            let re = t.path(&format!("re-{out}.mp4"));
            let probe = |p: &Path| run("ffprobe", &["-v", "error", "-show_entries", "stream=codec_name,profile,level,pix_fmt", "-of", "flat", s(p)]).unwrap().1;
            assert_eq!(probe(&re), probe(&t.path(out)));
            c
        })
    };
    let x265 = ["-preset", "ultrafast", "-x265-params", "log-level=none:bframes=3", "-tag:v", "hvc1"];
    if let Some(c) = codec("hvc1.1.6.L", "hevc.mp4", "libx265", &x265, true) {
        assert!(c.ends_with(".90"), "{c}");
    }
    codec("vp09.00.", "vp9.mp4", "libvpx-vp9", &["-deadline", "realtime", "-cpu-used", "8"], false);
    if codec("av01.0.", "av1.mp4", "libsvtav1", &["-preset", "12", "-svtav1-params", "enable-overlays=0"], false).is_none() {
        codec("av01.0.", "av1b.mp4", "libaom-av1", &["-cpu-used", "8", "-usage", "realtime"], false);
    }
    if has_encoder("libopus") {
        for (name, ch) in [("o1.mp4", "1"), ("o2.mp4", "2"), ("o6.mp4", "6")] {
            let m = round_trip(&t, name, &[AUDIO, &["-c:a", "libopus", "-ac", ch]].concat(), true);
            let a = &m.tracks[0];
            assert_eq!((a.codec.as_str(), a.sample_rate, a.channels.to_string().as_str()), ("opus", 48000, ch));
            assert!(a.description.starts_with(b"OpusHead\x01"));
        }
    }
    if has_encoder("libmp3lame") {
        let m = round_trip(&t, "m.mp4", &[AUDIO, &["-c:a", "libmp3lame"]].concat(), true);
        assert_eq!(m.tracks[0].codec, "mp3");
    }
}

#[test]
fn mov_con_pcm() {
    if !available() {
        return;
    }
    let t = Tmp::new("pcm");
    for (enc, codec, file) in [
        ("pcm_s16le", "pcm-s16", "a.mov"),
        ("pcm_s24le", "pcm-s24", "b.mov"),
        ("pcm_f32le", "pcm-f32", "c.mov"),
        ("pcm_s16be", "twos", "d.mov"),
    ] {
        let p = t.path(file);
        ffmpeg(&[AUDIO, &["-ac", "2", "-c:a", enc, s(&p)]].concat());
        let (m, bytes) = load(&p);
        let a = &m.tracks[0];
        assert_eq!((a.codec.as_str(), a.sample_rate, a.channels), (codec, 48000, 2));
        let data: Vec<u8> = a.samples.iter().flat_map(|x| &bytes[x.offset as usize..][..x.size as usize]).copied().collect();
        assert!(data == ffmpeg(&["-i", s(&p), "-f", &enc[4..], "-"]), "{enc}");
        assert!((a.duration_us - 3_000_000).abs() <= 1);
        let end = a.samples.last().unwrap();
        assert!((end.pts_us + end.dur_us - 3_000_000).abs() <= 1);
    }
}

/// Fotogramas RGBA de prueba. `testsrc2` solo genera tamaños pares.
fn rgba_frames(w: u32, h: u32, n: u32) -> Vec<Vec<u8>> {
    let src = format!("testsrc2=size={w}x{h}:rate=10");
    let raw = ffmpeg(&["-f", "lavfi", "-i", &src, "-frames:v", &n.to_string(), "-pix_fmt", "rgba", "-f", "rawvideo", "-"]);
    assert_eq!(raw.len(), (w * h * 4 * n) as usize);
    raw.chunks((w * h * 4) as usize).map(<[u8]>::to_vec).collect()
}

#[test]
fn gif_animado() {
    if !available() {
        return;
    }
    let t = Tmp::new("gif");
    let (w, h) = (322u32, 200u32);
    let src = rgba_frames(w, h, 6);
    for dither in [false, true] {
        let o = gif::GifFrameOpts { width: w as u16, height: h as u16, delay_cs: 10, dither, transparent: false };
        let mut file = gif::header(w as u16, h as u16, 0);
        src.iter().for_each(|f| file.extend(gif::encode_frame(f, &o)));
        file.extend(gif::trailer());
        let p = t.path("a.gif");
        std::fs::write(&p, file).unwrap();
        let out = ffmpeg(&["-i", s(&p), "-fps_mode", "passthrough", "-pix_fmt", "rgba", "-f", "rawvideo", "-"]);
        assert_eq!(out.len(), src.len() * (w * h * 4) as usize);
        let err: f64 = out.iter().zip(src.iter().flatten()).map(|(a, b)| (f64::from(*a) - f64::from(*b)).powi(2)).sum();
        let psnr = 10.0 * (255.0 * 255.0 / (err / out.len() as f64)).log10();
        eprintln!("GIF dither={dither}: PSNR {psnr:.1} dB");
        assert!(psnr > if dither { 31.0 } else { 34.0 }, "PSNR {psnr}");
        assert!((duration(&p) - 0.6).abs() < 0.011);
    }
    // Transparencia: el círculo se mueve sin dejar rastro.
    let o = gif::GifFrameOpts { width: 64, height: 64, delay_cs: 5, dither: true, transparent: true };
    let mut file = gif::header(64, 64, 3);
    let mut want = Vec::new();
    for k in 0..4i32 {
        let f: Vec<u8> = (0..64 * 64).flat_map(|i| {
            let inside = (i % 64 - 12 - k * 12).pow(2) + (i / 64 - 32).pow(2) < 100;
            [255, 0, 0, if inside { 255 } else { 0 }]
        }).collect();
        want.extend(f.chunks(4).map(|p| p[3]));
        file.extend(gif::encode_frame(&f, &o));
    }
    file.extend(gif::trailer());
    let p = t.path("t.gif");
    std::fs::write(&p, file).unwrap();
    let out = ffmpeg(&["-i", s(&p), "-fps_mode", "passthrough", "-pix_fmt", "rgba", "-f", "rawvideo", "-"]);
    assert!(out.chunks(4).map(|p| p[3]).eq(want));
}

#[test]
fn png_exacto() {
    if !available() {
        return;
    }
    let t = Tmp::new("png");
    for (w, h) in [(322, 200), (1, 1), (65, 3)] {
        let mut f = if w > 8 && h > 8 { rgba_frames(w, h, 1).remove(0) } else { (0..w * h * 4).map(|i| (i * 31) as u8).collect() };
        f.iter_mut().skip(3).step_by(4).enumerate().for_each(|(i, a)| *a = (i / 3) as u8);
        for level in [0, 1, 6, 9] {
            let p = t.path("a.png");
            std::fs::write(&p, png::encode_rgba(&f, w, h, level)).unwrap();
            assert!(ffmpeg(&["-i", s(&p), "-pix_fmt", "rgba", "-f", "rawvideo", "-"]) == f, "{w}x{h} nivel {level}");
        }
    }
}

#[test]
fn wav_legible() {
    if !available() {
        return;
    }
    let t = Tmp::new("wav");
    let l: Vec<f32> = (0..4410).map(|i| (i as f32 * 0.05).sin()).collect();
    let r: Vec<f32> = l.iter().map(|v| -v).collect();
    let w = wav::encode_pcm16(&[&l, &r], 44100);
    let p = t.path("a.wav");
    std::fs::write(&p, &w).unwrap();
    assert!(ffmpeg(&["-i", s(&p), "-f", "s16le", "-"]) == w[44..]);
    assert!((duration(&p) - 0.1).abs() < 1e-3);
}

#[test]
fn zip_con_python() {
    if run("python3", &["-I", "-c", "0"]).is_none_or(|r| !r.0) {
        eprintln!("omitida: python3 no disponible");
        return;
    }
    let t = Tmp::new("zip");
    let big: Vec<u8> = (0..6_000_000u32).map(|i| (i.wrapping_mul(i) >> 7) as u8).collect();
    let mut z = zip::ZipWriter::new();
    z.add("proyecto.xml", b"<scene/>");
    z.add("medios/ñandú.bin", &big);
    let p = t.path("a.zip");
    std::fs::write(&p, z.finish().concat()).unwrap();
    let check = "import sys,zipfile\nz=zipfile.ZipFile(sys.argv[1])\nassert z.testzip() is None\n\
                 assert z.namelist()==['proyecto.xml','medios/ñandú.bin'],z.namelist()\n\
                 assert z.read('proyecto.xml')==b'<scene/>'\nassert len(z.read('medios/ñandú.bin'))==6000000";
    let r = run("python3", &["-I", "-c", check, s(&p)]).unwrap();
    assert!(r.0, "{}", r.2);

    // Y al revés: deflate, directorios y escritura en flujo (con descriptor).
    let make = "import sys,zipfile\n\
                class S:\n def __init__(s,f): s.f=f\n def write(s,b): return s.f.write(b)\n def flush(s): s.f.flush()\n\
                f=open(sys.argv[1],'wb')\n\
                z=zipfile.ZipFile(S(f),'w',zipfile.ZIP_DEFLATED)\n\
                z.writestr('dir/','')\nz.writestr('dir/á.txt','hola '*1000)\n\
                z.writestr('s.bin',bytes(range(256)),zipfile.ZIP_STORED)\nz.comment=b'nota'\nz.close()\nf.close()";
    let p = t.path("b.zip");
    let r = run("python3", &["-I", "-c", make, s(&p)]).unwrap();
    assert!(r.0, "{}", r.2);
    let got = zip::read(&std::fs::read(&p).unwrap()).unwrap();
    assert_eq!(got.len(), 2);
    assert_eq!(got[0], ("dir/á.txt".to_string(), "hola ".repeat(1000).into_bytes()));
    assert_eq!(got[1], ("s.bin".to_string(), (0..=255).collect()));
}
