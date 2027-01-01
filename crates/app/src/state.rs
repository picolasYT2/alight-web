//! Estado central de la aplicación, edición con historial y bucle de dibujo.

use crate::audio::Audio;
use crate::dom::*;
use crate::gfx::Gfx;
use crate::media::MediaBank;
use crate::timeline::Timeline;
use crate::ui::Ui;
use crate::{fonts, store};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use vaiven_core::edit::{self, History};
use vaiven_core::*;
use vaiven_render::{Quality, TexRef};
use wasm_bindgen::prelude::*;

#[derive(Default, Clone, Copy)]
pub struct Dirty {
    pub preview: bool,
    pub timeline: bool,
    pub panel: bool,
    pub sync: bool,
}

/// Herramienta activa sobre el lienzo.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tool {
    #[default]
    Select,
    Draw,
    Pen,
    Nodes,
}

pub struct App {
    pub doc: Rc<Project>,
    pub hist: History,
    pub path: Vec<Id>,
    pub sel: Vec<Id>,
    /// Instante global (ms).
    pub time: f64,
    pub playing: bool,
    pub looping: bool,
    play_from: f64,
    play_clock: f64,
    play_audio: Option<f64>,
    pub tool: Tool,
    pub tab: String,
    /// Propiedad en foco para el editor de curvas.
    pub focus: Option<String>,
    pub gfx: Option<Gfx>,
    pub bank: MediaBank,
    pub audio: Audio,
    pub dirty: Dirty,
    base: Option<Rc<Project>>,
    pub clip: Option<Clip_>,
    pub tl: Timeline,
    pub ui: Option<Ui>,
    pub binds: Vec<Box<dyn Fn(&App)>>,
    pub rev: u64,
    frames: HashMap<(i64, u32), TexRef>,
    frames_rev: u64,
    pub level: usize,
    slow: f64,
    last_tick: f64,
    save_at: Option<f64>,
    pub saving: bool,
    pub thumb: String,
    thumb_at: f64,
    pub snap: bool,
    pub zoom: f64,
    pub pan: [f64; 2],
    pub exporting: bool,
    pub shown: u64,
    pub fps_real: f64,
}

/// Portapapeles interno.
pub struct Clip_ {
    pub layers: Vec<Layer>,
    pub project: String,
    pub media: Vec<Media>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static WAKE: Cell<bool> = const { Cell::new(false) };
}
pub const LEVELS: [f64; 5] = [1., 0.75, 0.5, 0.35, 0.25];

pub fn install(a: App) {
    APP.with(|s| *s.borrow_mut() = Some(a));
}
/// Acceso exclusivo y breve al estado.
pub fn app<R>(f: impl FnOnce(&mut App) -> R) -> R {
    APP.with(|s| f(s.borrow_mut().as_mut().expect("aplicación iniciada")))
}
/// Pide redibujar desde callbacks que pueden ocurrir durante un préstamo.
pub fn wake_preview() {
    WAKE.with(|w| w.set(true));
}

impl App {
    pub fn new(bank: MediaBank) -> Self {
        App {
            doc: Rc::new(Project::new("", "", 1080., 1080., 30.)),
            hist: History::default(),
            path: vec![],
            sel: vec![],
            time: 0.,
            playing: false,
            looping: false,
            play_from: 0.,
            play_clock: 0.,
            play_audio: None,
            tool: Tool::Select,
            tab: "move".into(),
            focus: None,
            gfx: None,
            bank,
            audio: Audio::default(),
            dirty: Dirty::default(),
            base: None,
            clip: None,
            tl: Timeline::default(),
            ui: None,
            binds: vec![],
            rev: 0,
            frames: HashMap::new(),
            frames_rev: 0,
            level: 0,
            slow: 0.,
            last_tick: 0.,
            save_at: None,
            saving: false,
            thumb: String::new(),
            thumb_at: 0.,
            snap: true,
            zoom: 1.,
            pan: [0., 0.],
            exporting: false,
            shown: 0,
            fps_real: 0.,
        }
    }

    // ------------------------------------------------------------ consulta
    pub fn scene(&self) -> Scene<'_> {
        edit::comp(&self.doc, &self.path)
    }
    /// Tiempo dentro de la composición abierta.
    pub fn local(&self) -> f64 {
        self.time - edit::offset(&self.doc, &self.path)
    }
    pub fn primary(&self) -> Option<Id> {
        self.sel.last().copied()
    }
    pub fn layer(&self) -> Option<&Layer> {
        edit::find(self.scene().layers, self.primary()?)
    }
    /// Tiempo relativo a la capa principal.
    pub fn lt(&self) -> f64 {
        self.layer().map_or(0., |l| self.local() - l.start)
    }
    pub fn dur(&self) -> f64 {
        if self.path.is_empty() {
            self.doc.dur()
        } else {
            self.scene().layers.iter().map(|l| l.end).fold(0., f64::max)
        }
    }

    // ------------------------------------------------------------- edición
    fn touched(&mut self, panel: bool) {
        self.rev += 1;
        self.save_at = Some(now() + 900.);
        self.dirty.preview = true;
        self.dirty.timeline = true;
        self.dirty.sync = true;
        self.dirty.panel |= panel;
    }
    /// Cambio con un paso de deshacer.
    pub fn edit<R>(&mut self, f: impl FnOnce(&mut Project, &[Id]) -> R) -> R {
        self.commit();
        let before = self.doc.clone();
        let path = self.path.clone();
        let r = f(Rc::make_mut(&mut self.doc), &path);
        if *before != *self.doc {
            self.hist.push(before);
            self.touched(true);
        }
        r
    }
    pub fn edit_layer(&mut self, f: impl FnOnce(&mut Layer)) {
        let Some(id) = self.primary() else { return };
        self.edit(|p, path| {
            if let Some(l) = edit::find_mut(edit::layers_mut(p, path), id) {
                f(l)
            }
        });
    }
    /// Aplica a todas las capas seleccionadas.
    pub fn edit_sel(&mut self, mut f: impl FnMut(&mut Layer)) {
        let ids = self.sel.clone();
        self.edit(|p, path| {
            for l in edit::layers_mut(p, path).iter_mut().filter(|l| ids.contains(&l.id)) {
                f(l)
            }
        });
    }
    /// Abre un gesto continuo: todo lo que siga es un solo paso de deshacer.
    pub fn begin(&mut self) {
        if self.base.is_none() {
            self.base = Some(self.doc.clone());
        }
    }
    pub fn live(&mut self, f: impl FnOnce(&mut Project, &[Id])) {
        self.begin();
        let path = self.path.clone();
        f(Rc::make_mut(&mut self.doc), &path);
        self.touched(false);
    }
    /// Reinicia el gesto sobre el documento original (arrastres absolutos).
    pub fn live_from_base(&mut self, f: impl FnOnce(&mut Project, &[Id])) {
        self.begin();
        if let Some(b) = &self.base {
            self.doc = b.clone();
        }
        self.live(f);
    }
    pub fn commit(&mut self) {
        if let Some(b) = self.base.take() {
            if *b != *self.doc {
                // Solo se reconstruye el panel si aparecen o desaparecen tramos animados:
                // hacerlo siempre anularía el clic que provocó la confirmación.
                let spans = |p: &Project| {
                    let mut n = 0;
                    edit::walk(&p.layers, &mut |l| l.each_prop(&mut |_, q| n += (q.keys.len() > 1) as usize));
                    n
                };
                let changed = spans(&b) != spans(&self.doc);
                self.hist.push(b);
                self.touched(changed);
            }
        }
    }
    pub fn cancel(&mut self) {
        if let Some(b) = self.base.take() {
            self.doc = b;
            self.touched(true);
        }
    }
    fn restore(&mut self, d: Rc<Project>) {
        self.doc = d;
        let ids: Vec<Id> = self.scene().layers.iter().map(|l| l.id).collect();
        self.sel.retain(|i| ids.contains(i));
        while !self.path.is_empty() && !self.path_ok() {
            self.path.pop();
            self.sel.clear();
        }
        self.touched(true);
    }
    fn path_ok(&self) -> bool {
        let mut ls = &self.doc.layers;
        for id in &self.path {
            match edit::find(ls, *id).map(|l| &l.kind) {
                Some(Kind::Group(g)) => ls = &g.layers,
                _ => return false,
            }
        }
        true
    }
    pub fn undo(&mut self) {
        self.cancel();
        if let Some(d) = self.hist.undo(self.doc.clone()) {
            self.restore(d);
        }
    }
    pub fn redo(&mut self) {
        self.cancel();
        if let Some(d) = self.hist.redo(self.doc.clone()) {
            self.restore(d);
        }
    }
    /// Cambia componentes de una propiedad de la capa principal (en vivo).
    pub fn set_prop(&mut self, path: &str, f: impl Fn(&mut [f64; 4])) {
        let (Some(id), t) = (self.primary(), self.lt()) else { return };
        self.live(|p, pa| {
            if let Some(q) = edit::find_mut(edit::layers_mut(p, pa), id).and_then(|l| l.prop_mut(path)) {
                let mut v = q.at(t);
                f(&mut v);
                q.set(t, v);
            }
        });
    }
    pub fn toggle_key(&mut self, path: &str) {
        let t = self.lt();
        let p = path.to_string();
        self.edit_layer(|l| {
            if let Some(q) = l.prop_mut(&p) {
                q.toggle_key(t);
            }
        });
    }
    pub fn select(&mut self, id: Option<Id>, add: bool) {
        match id {
            None => self.sel.clear(),
            Some(i) if add => {
                if let Some(k) = self.sel.iter().position(|s| *s == i) {
                    self.sel.remove(k);
                } else {
                    self.sel.push(i);
                }
            }
            Some(i) => self.sel = vec![i],
        }
        self.focus = None;
        if self.tool == Tool::Nodes {
            self.tool = Tool::Select;
        }
        self.redraw(true);
    }
    pub fn redraw(&mut self, panel: bool) {
        self.dirty.preview = true;
        self.dirty.timeline = true;
        self.dirty.sync = true;
        self.dirty.panel |= panel;
    }
    pub fn enter(&mut self, id: Id) {
        self.path.push(id);
        self.sel.clear();
        self.tl.scroll = [0., 0.];
        self.redraw(true);
    }
    pub fn leave(&mut self) {
        if let Some(i) = self.path.pop() {
            self.sel = vec![i];
            self.redraw(true);
        }
    }

    // -------------------------------------------------------- reproducción
    pub fn seek(&mut self, t: f64) {
        let was = self.playing;
        if was {
            self.stop();
        }
        self.time = self.doc.snap(t).max(edit::offset(&self.doc, &self.path)).max(0.);
        self.dirty.preview = true;
        self.dirty.timeline = true;
        self.dirty.sync = true;
        if was {
            self.play();
        }
    }
    pub fn play(&mut self) {
        let off = edit::offset(&self.doc, &self.path);
        let end = off + self.dur();
        if end - off < 1. {
            return;
        }
        if self.time >= end - self.doc.frame() * 0.5 {
            self.time = off;
        }
        self.playing = true;
        self.bank.playing = true;
        self.play_from = self.time;
        self.play_clock = now();
        let d = self.doc.clone();
        self.play_audio = self.audio.play(&d, self.time);
        self.slow = 0.;
        self.dirty.sync = true;
    }
    pub fn stop(&mut self) {
        self.playing = false;
        self.bank.playing = false;
        self.bank.pause_all();
        self.audio.stop();
        self.time = self.doc.snap(self.time);
        self.redraw(false);
    }
    fn advance(&mut self) {
        // El reloj de audio manda si está sonando; si no, el del sistema.
        let el = match (self.play_audio, self.audio.running()) {
            (Some(w), Some(c)) => ((c - w) * 1000.).max(0.),
            _ => now() - self.play_clock,
        };
        let off = edit::offset(&self.doc, &self.path);
        let end = off + self.dur();
        let t = self.play_from + el;
        if t >= end {
            if self.looping {
                self.time = off;
                self.play();
            } else {
                self.stop();
                self.time = self.doc.snap((end - self.doc.frame()).max(off));
            }
        } else {
            self.time = t;
        }
        self.dirty.preview = true;
        self.dirty.timeline = true;
        self.dirty.sync = true;
    }

    // ------------------------------------------------------------- dibujo
    /// Densidad ideal: un píxel de textura por píxel de pantalla, hasta 1:1.
    fn density(&self) -> f64 {
        let css = self.ui.as_ref().map_or(300., |u| u.stage_size.get()[0]);
        let dpr = win().device_pixel_ratio().min(2.5);
        (css * dpr / self.scene().w).clamp(0.05, 1.)
    }
    fn budget(&self) -> u64 {
        if mobile() {
            72 << 20
        } else {
            320 << 20
        }
    }
    pub fn cached(&self, frame: i64) -> bool {
        self.frames_rev == self.rev && self.frames.keys().any(|k| k.0 == frame)
    }
    pub fn has_cache(&self) -> bool {
        self.frames_rev == self.rev && !self.frames.is_empty()
    }
    pub fn drop_frames(&mut self) {
        self.frames.clear();
    }

    fn render(&mut self) {
        let lv = if self.playing { LEVELS[self.level] } else { 1. };
        let density = self.density() * lv;
        let Some(mut g) = self.gfx.take() else { return };
        if self.frames_rev != self.rev {
            self.frames.clear();
            self.frames_rev = self.rev;
        }
        let fr = self.doc.frame();
        let n = (self.time / fr + 1e-3).floor() as i64;
        let t = n as f64 * fr - edit::offset(&self.doc, &self.path);
        let key = (n, self.path.len() as u32 * 100_000 + (density * 4096.) as u32);
        // Al reproducir se acepta un fotograma guardado a otra calidad.
        let hit = self.frames.get(&key).or_else(|| {
            self.playing.then(|| self.frames.iter().find(|f| f.0 .0 == n && f.0 .1 / 100_000 == key.1 / 100_000).map(|f| f.1))?
        });
        let tex = if let Some(t) = hit {
            t.clone()
        } else {
            self.bank.pending = false;
            let doc = self.doc.clone();
            let s = edit::comp(&doc, &self.path);
            let bg = if self.path.is_empty() { Some(doc.bg) } else { None };
            let q = Quality { density, blur_samples: if self.playing { 8 } else { 16 } };
            let tex = g.r.render(&doc, &s, t, bg, q, &mut self.bank);
            let mut moving = false;
            edit::walk(s.layers, &mut |l| {
                moving |= l.media().and_then(|m| doc.media(m)).is_some_and(|m| m.kind == MediaKind::Video);
            });
            let used: u64 = self.frames.values().map(|t| t.w as u64 * t.h as u64 * 4).sum();
            if self.playing && !moving && used < self.budget() {
                self.frames.insert(key, tex.clone());
            }
            tex
        };
        g.resize(tex.w, tex.h);
        if g.show(&tex) {
            self.shown += 1;
        } else {
            self.dirty.preview = true;
        }
        // Miniatura del proyecto: como mucho cada 4 s y nunca al reproducir.
        if !self.playing && self.path.is_empty() && self.save_at.is_some() && now() - self.thumb_at > 4000. {
            self.thumb_at = now();
            if let Some(u) = &self.ui {
                self.thumb = u.snapshot();
            }
        }
        self.gfx = Some(g);
        self.bank.sweep();
    }

    fn adapt(&mut self, dt: f64) {
        let target = self.doc.frame().max(16.7);
        self.fps_real = self.fps_real * 0.9 + 1000. / dt.max(1.) * 0.1;
        // Promedio con histéresis: baja rápido y sube con cautela.
        self.slow = self.slow * 0.9 + (if dt > target * 1.45 { (dt / target).min(6.) - 0.45 } else if dt < target * 1.1 { -0.25 } else { 0. });
        if self.slow > 3. && self.level + 1 < LEVELS.len() {
            self.level += 1;
            self.slow = 0.;
        } else if self.slow < -2.2 && self.level > 0 {
            self.level -= 1;
            self.slow = 0.;
        }
    }
}

/// Un ciclo del bucle principal.
fn tick() {
    let save = app(|a| {
        let t = now();
        let dt = t - a.last_tick;
        a.last_tick = t;
        if WAKE.with(|w| w.replace(false)) {
            a.dirty.preview = true;
        }
        if a.ui.is_none() {
            return None;
        }
        if a.playing {
            a.advance();
            a.adapt(dt);
        }
        let d = std::mem::take(&mut a.dirty);
        if d.panel {
            crate::ui::rebuild(a);
        }
        if d.sync || d.panel {
            let b = std::mem::take(&mut a.binds);
            b.iter().for_each(|f| f(a));
            a.binds = b;
            crate::ui::sync(a);
        }
        if d.timeline {
            crate::timeline::draw(a);
        }
        // Durante la exportación la GPU se reserva para el trabajo final.
        if d.preview && !(a.exporting && a.playing) {
            a.render();
        }
        if d.preview || d.sync {
            crate::stage::draw(a);
        }
        if !a.playing && !a.saving && a.save_at.is_some_and(|s| t > s) {
            a.save_at = None;
            a.saving = true;
            return Some((a.doc.clone(), a.thumb.clone()));
        }
        None
    });
    if let Some((d, th)) = save {
        spawn(async move {
            let mut p = (*d).clone();
            p.modified = js_sys::Date::now();
            let r = store::save(&p, &th).await;
            app(|a| {
                a.saving = false;
                if let Some(u) = &a.ui {
                    u.saved(r.is_ok());
                }
            });
            if let Err(e) = r {
                crate::ui::toast(&format!("No se pudo guardar: {e}"));
            }
        });
    }
}

/// Guarda de inmediato (al salir del editor o al ocultar la página).
pub async fn save_now() {
    let d = app(|a| {
        a.commit();
        a.save_at = None;
        (!a.doc.id.is_empty()).then(|| (a.doc.clone(), a.thumb.clone()))
    });
    if let Some((d, th)) = d {
        let mut p = (*d).clone();
        p.modified = js_sys::Date::now();
        if let Err(e) = store::save(&p, &th).await {
            crate::ui::toast(&format!("No se pudo guardar: {e}"));
        }
    }
}

pub fn run_loop() {
    thread_local!(static CB: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) });
    fn next() {
        CB.with(|c| {
            if let Some(c) = c.borrow().as_ref() {
                let _ = win().request_animation_frame(wasm_bindgen::JsCast::unchecked_ref(c.as_ref()));
            }
        });
    }
    CB.with(|c| {
        *c.borrow_mut() = Some(Closure::new(|| {
            tick();
            next();
        }))
    });
    next();
}

// -------------------------------------------------------------- recursos

/// Carga en segundo plano los medios, el audio y las fuentes de un proyecto.
pub async fn load_assets(p: Rc<Project>) {
    for f in fonts::used(&p) {
        use_font(f);
    }
    for m in &p.media {
        if app(|a| a.doc.id != p.id) {
            return;
        }
        match store::media(&p.id, m.id).await {
            Some(b) => attach(m.clone(), b).await,
            None => set_missing(m.id, true),
        }
    }
}
fn set_missing(id: Id, v: bool) {
    app(|a| {
        if let Some(m) = Rc::make_mut(&mut a.doc).media.iter_mut().find(|m| m.id == id) {
            m.missing = v;
        }
        a.redraw(true);
    });
}
pub fn use_font(name: String) {
    spawn(async move {
        if fonts::load(name).await {
            app(|a| {
                a.bank.ras.clear();
                if let Some(g) = &mut a.gfx {
                    g.r.clear_cache();
                }
                a.drop_frames();
                a.redraw(false);
            });
        }
    });
}
/// Pone a disposición del editor un archivo ya guardado.
pub async fn attach(m: Media, b: web_sys::Blob) {
    let bmp = if m.kind == MediaKind::Image { crate::media::image(&b, 4096).await.ok() } else { None };
    app(|a| {
        a.bank.add(m.id, b.clone(), bmp);
        a.redraw(false);
    });
    set_missing(m.id, false);
    if m.audio && m.kind != MediaKind::Image {
        let b = b.clone();
        let id = m.id;
        spawn(async move {
            if let Some(c) = app(|a| a.audio.context()) {
                let r = crate::audio::decode(c, b).await;
                app(|a| {
                    a.audio.store(id, r);
                    a.dirty.timeline = true;
                });
            }
        });
    }
    if m.kind != MediaKind::Audio {
        spawn(async move {
            let v = crate::media::thumbs(b, m.kind).await;
            app(|a| {
                a.bank.thumbs.insert(m.id, v);
                a.dirty.timeline = true;
            });
        });
    }
}
