//! Motor de audio: decodificación, mezcla programada en Web Audio (vista
//! previa) y mezcla fuera de línea con el mismo grafo (exportación).

use crate::dom::*;
use std::collections::{HashMap, HashSet};
use vaiven_core::*;
use wasm_bindgen::JsCast;
use web_sys::{AudioBuffer, AudioBufferSourceNode, AudioContext, BaseAudioContext, Blob, OfflineAudioContext};

pub const PEAKS_PER_S: f64 = 50.;

#[derive(Default)]
pub struct Audio {
    pub ctx: Option<AudioContext>,
    pub buf: HashMap<Id, AudioBuffer>,
    rev: HashMap<Id, AudioBuffer>,
    /// Sin pista de audio o imposible de decodificar.
    pub silent: HashSet<Id>,
    pub peaks: HashMap<Id, Vec<u8>>,
    nodes: Vec<AudioBufferSourceNode>,
}

/// Fragmento sonoro con tiempos globales.
pub struct Piece<'a> {
    pub l: &'a Layer,
    pub media: Id,
    /// Inicio global de la capa y ventana audible (recortada por sus grupos).
    pub t0: f64,
    pub from: f64,
    pub to: f64,
}

pub fn pieces<'a>(p: &'a Project, ls: &'a [Layer], off: f64, lo: f64, hi: f64, out: &mut Vec<Piece<'a>>) {
    for l in ls.iter().filter(|l| !l.hidden) {
        let (s, e) = ((l.start + off).max(lo), (l.end + off).min(hi));
        if e <= s {
            continue;
        }
        if let Kind::Group(g) = &l.kind {
            pieces(p, &g.layers, off + l.start, s, e, out);
        } else if let Some(m) = l.media() {
            let has = p.media(m).is_some_and(|m| m.audio);
            // Con remapeo de tiempo no hay una velocidad constante que reproducir.
            if has && !l.clip.mute && !l.clip.remap.animated() {
                out.push(Piece { l, media: m, t0: l.start + off, from: s, to: e });
            }
        }
    }
}

fn reversed(ctx: &BaseAudioContext, b: &AudioBuffer) -> Option<AudioBuffer> {
    let r = ctx.create_buffer(b.number_of_channels(), b.length(), b.sample_rate()).ok()?;
    for c in 0..b.number_of_channels() {
        let mut d = b.get_channel_data(c).ok()?;
        d.reverse();
        r.copy_to_channel(&d, c as i32).ok()?;
    }
    Some(r)
}

impl Audio {
    pub fn context(&mut self) -> Option<AudioContext> {
        if self.ctx.is_none() {
            self.ctx = AudioContext::new().ok();
        }
        self.ctx.clone()
    }

    pub fn store(&mut self, id: Id, b: Option<AudioBuffer>) {
        let Some(b) = b else {
            self.silent.insert(id);
            return;
        };
        let sr = b.sample_rate() as f64;
        let step = (sr / PEAKS_PER_S).max(1.) as usize;
        if let Ok(d) = b.get_channel_data(0) {
            let pk = d
                .chunks(step)
                .map(|c| (c.iter().step_by(4).fold(0f32, |m, v| m.max(v.abs())).min(1.) * 255.) as u8)
                .collect();
            self.peaks.insert(id, pk);
        }
        self.silent.remove(&id);
        self.buf.insert(id, b);
    }

    /// Programa los fragmentos en `ctx`. `from` es el instante global que
    /// suena en `when` segundos del reloj de audio.
    pub fn schedule(&mut self, ctx: &BaseAudioContext, ps: &[Piece], from: f64, when: f64) -> Vec<AudioBufferSourceNode> {
        let mut out = vec![];
        for p in ps {
            let Some(b) = self.buf.get(&p.media).cloned() else { continue };
            let start = p.from.max(from);
            if start >= p.to {
                continue;
            }
            let c = &p.l.clip;
            let bd = b.duration();
            let total = (p.l.end - p.l.start) / 1000.;
            let u = (start - p.t0) / 1000.;
            let (buf, mut pos) = if c.reverse {
                let r = match self.rev.get(&p.media) {
                    Some(r) => r.clone(),
                    None => {
                        let Some(r) = reversed(ctx, &b) else { continue };
                        self.rev.insert(p.media, r.clone());
                        r
                    }
                };
                (r, bd - (c.start / 1000. + (total - u) * c.speed))
            } else {
                (b, c.start / 1000. + u * c.speed)
            };
            let Ok(n) = ctx.create_buffer_source() else { continue };
            n.set_buffer(Some(&buf));
            n.playback_rate().set_value(c.speed as f32);
            let mut at = when + (start - from) / 1000.;
            let end = when + (p.to - from) / 1000.;
            if c.looped && !c.reverse {
                let (a, len) = (c.start / 1000., bd - c.start / 1000.);
                if len <= 0.01 {
                    continue;
                }
                n.set_loop(true);
                n.set_loop_start(a);
                n.set_loop_end(bd);
                pos = a + (pos - a).rem_euclid(len);
            } else if pos < 0. {
                at += -pos / c.speed;
                pos = 0.;
            }
            if pos >= bd || at >= end {
                continue;
            }
            let (Ok(g), Ok(pan)) = (ctx.create_gain(), ctx.create_stereo_panner()) else { continue };
            // Curva de volumen muestreada cada 20 ms.
            let dur = p.l.dur();
            let secs = end - at;
            let lt = |k: f64| start - p.t0 + ((at - when) * 1000. - (start - from)) + k * secs * 1000.;
            let steps = ((secs * 50.) as usize).clamp(2, 60_000);
            let plain = !c.volume.animated() && c.fade_in <= 0. && c.fade_out <= 0.;
            if plain {
                g.gain().set_value(c.gain(0., dur) as f32);
            } else {
                let mut v: Vec<f32> =
                    (0..steps).map(|i| c.gain(lt(i as f64 / (steps - 1) as f64), dur) as f32).collect();
                let _ = g.gain().set_value_curve_at_time(&mut v, at, secs.max(0.02));
            }
            if c.pan.animated() {
                let mut v: Vec<f32> = (0..steps)
                    .map(|i| c.pan.f(lt(i as f64 / (steps - 1) as f64)).clamp(-1., 1.) as f32)
                    .collect();
                let _ = pan.pan().set_value_curve_at_time(&mut v, at, secs.max(0.02));
            } else {
                pan.pan().set_value(c.pan.v[0].clamp(-1., 1.) as f32);
            }
            let _ = n.connect_with_audio_node(&g);
            let _ = g.connect_with_audio_node(&pan);
            let _ = pan.connect_with_audio_node(&ctx.destination());
            let _ = n.start_with_when_and_grain_offset(at, pos);
            #[allow(deprecated)]
            let _ = n.stop_with_when(end);
            out.push(n);
        }
        out
    }

    /// Inicia la reproducción; devuelve el reloj de audio del instante `from`.
    pub fn play(&mut self, p: &Project, from: f64) -> Option<f64> {
        self.stop();
        let mut v = vec![];
        pieces(p, &p.layers, 0., 0., f64::MAX, &mut v);
        if v.is_empty() {
            return None;
        }
        let ctx = self.context()?;
        let _ = ctx.resume();
        let when = ctx.current_time() + 0.06;
        self.nodes = self.schedule(&ctx, &v, from, when);
        Some(when)
    }
    pub fn stop(&mut self) {
        for n in self.nodes.drain(..) {
            #[allow(deprecated)]
            let _ = n.stop();
            let _ = n.disconnect();
        }
    }
    pub fn running(&self) -> Option<f64> {
        let c = self.ctx.as_ref()?;
        (c.state() == web_sys::AudioContextState::Running).then(|| c.current_time())
    }
}

/// Decodifica la pista de audio de un archivo.
pub async fn decode(ctx: AudioContext, b: Blob) -> Option<AudioBuffer> {
    let a = wait(b.array_buffer()).await.ok()?;
    wait(ctx.decode_audio_data(a.unchecked_ref()).ok()?).await.ok()?.dyn_into().ok()
}

/// Mezcla el proyecto completo; `None` si no hay nada que suene.
pub fn offline(a: &mut Audio, p: &Project, from: f64, to: f64, rate: f32) -> Option<js_sys::Promise> {
    let mut v = vec![];
    pieces(p, &p.layers, 0., 0., f64::MAX, &mut v);
    v.retain(|q| a.buf.contains_key(&q.media) && q.to > from && q.from < to);
    if v.is_empty() {
        return None;
    }
    let n = ((to - from) / 1000. * rate as f64).ceil().max(1.) as u32;
    let ctx = OfflineAudioContext::new_with_number_of_channels_and_length_and_sample_rate(2, n, rate).ok()?;
    a.schedule(&ctx, &v, from, 0.);
    ctx.start_rendering().ok()
}
