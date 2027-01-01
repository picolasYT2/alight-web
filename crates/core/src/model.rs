//! Documento: proyecto, capas, rellenos, bordes, texto y efectos.
//!
//! Convenciones:
//! - tiempos en milisegundos; los fotogramas clave son relativos al inicio de su capa;
//! - el origen local de una capa es el centro de su contenido; Y crece hacia abajo;
//! - `layers[0]` es la capa superior.

use crate::anim::Prop;
use crate::math::Mat4;
use crate::motion::{self, Motion};
use crate::path::{Contour, Path};
use crate::shapes;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Id = u64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Blend {
    #[default]
    Normal,
    Darken,
    Multiply,
    ColorBurn,
    LinearBurn,
    Lighten,
    Screen,
    ColorDodge,
    Add,
    Overlay,
    SoftLight,
    HardLight,
    VividLight,
    LinearLight,
    PinLight,
    HardMix,
    Difference,
    Exclusion,
    Subtract,
    Divide,
    Hue,
    Saturation,
    Color,
    Luminosity,
    /// Conserva lo que está debajo solo donde esta capa es opaca.
    Mask,
    /// Perfora lo que está debajo donde esta capa es opaca.
    Erase,
    /// Máscaras por luminancia.
    LumaMask,
    LumaErase,
}

impl Blend {
    pub const ALL: [(Blend, &'static str); 28] = [
        (Blend::Normal, "Normal"),
        (Blend::Darken, "Oscurecer"),
        (Blend::Multiply, "Multiplicar"),
        (Blend::ColorBurn, "Subexponer color"),
        (Blend::LinearBurn, "Subexponer lineal"),
        (Blend::Lighten, "Aclarar"),
        (Blend::Screen, "Trama"),
        (Blend::ColorDodge, "Sobreexponer color"),
        (Blend::Add, "Sumar"),
        (Blend::Overlay, "Superponer"),
        (Blend::SoftLight, "Luz suave"),
        (Blend::HardLight, "Luz fuerte"),
        (Blend::VividLight, "Luz intensa"),
        (Blend::LinearLight, "Luz lineal"),
        (Blend::PinLight, "Luz focal"),
        (Blend::HardMix, "Mezcla definida"),
        (Blend::Difference, "Diferencia"),
        (Blend::Exclusion, "Exclusión"),
        (Blend::Subtract, "Restar"),
        (Blend::Divide, "Dividir"),
        (Blend::Hue, "Tono"),
        (Blend::Saturation, "Saturación"),
        (Blend::Color, "Color"),
        (Blend::Luminosity, "Luminosidad"),
        (Blend::Mask, "Máscara"),
        (Blend::Erase, "Recortar"),
        (Blend::LumaMask, "Máscara de luz"),
        (Blend::LumaErase, "Recorte de luz"),
    ];
    pub fn index(self) -> u32 {
        Self::ALL.iter().position(|b| b.0 == self).unwrap_or(0) as u32
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub pos: Prop,
    /// Rotación X, Y, Z en grados.
    pub rot: Prop,
    pub scale: Prop,
    pub skew: Prop,
    pub pivot: Prop,
    pub opacity: Prop,
}

impl Transform {
    pub fn at(x: f64, y: f64) -> Self {
        Transform {
            pos: Prop::new(&[x, y, 0.]),
            rot: Prop::new(&[0., 0., 0.]),
            scale: Prop::new(&[1., 1.]),
            skew: Prop::new(&[0., 0.]),
            pivot: Prop::new(&[0., 0.]),
            opacity: Prop::one(1.),
        }
    }
    pub fn matrix(&self, t: f64) -> Mat4 {
        self.matrix_with(t, &Motion::default())
    }
    /// Matriz con el aporte de los efectos de movimiento.
    pub fn matrix_with(&self, t: f64, m: &Motion) -> Mat4 {
        let (mut p, mut r, mut s) = (self.pos.at(t), self.rot.at(t), self.scale.at(t));
        let (k, a) = (self.skew.at(t), self.pivot.at(t));
        for i in 0..3 {
            p[i] += m.pos[i];
            r[i] += m.rot[i];
        }
        s[0] *= m.scale[0];
        s[1] *= m.scale[1];
        Mat4::translate(p[0], p[1], p[2])
            .mul(&Mat4::rot_z(r[2]))
            .mul(&Mat4::rot_y(r[1]))
            .mul(&Mat4::rot_x(r[0]))
            .mul(&Mat4::skew(k[0], k[1]))
            .mul(&Mat4::scale(s[0], s[1], 1.))
            .mul(&Mat4::translate(-a[0], -a[1], 0.))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FillKind {
    None,
    #[default]
    Solid,
    Linear,
    Radial,
    Sweep,
    Media,
    /// Muestra lo que hay debajo: base de las capas de ajuste.
    Backdrop,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fit {
    #[default]
    Cover,
    Contain,
    Stretch,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stop {
    pub at: f64,
    pub color: Prop,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fill {
    pub kind: FillKind,
    pub color: Prop,
    /// Extremos del degradado, en fracción del tamaño (-0.5..0.5).
    pub g0: Prop,
    pub g1: Prop,
    pub stops: Vec<Stop>,
    #[serde(default)]
    pub media: Option<Id>,
    #[serde(default)]
    pub fit: Fit,
    /// Encuadre del medio dentro de la figura: x, y (px), zoom y giro.
    pub frame: Prop,
}

impl Fill {
    pub fn solid(c: [f64; 4]) -> Self {
        Fill {
            kind: FillKind::Solid,
            color: Prop::new(&c),
            g0: Prop::new(&[0., -0.5]),
            g1: Prop::new(&[0., 0.5]),
            stops: vec![
                Stop { at: 0., color: Prop::new(&c) },
                Stop { at: 1., color: Prop::new(&[c[0] * 0.3, c[1] * 0.3, c[2] * 0.5, 1.]) },
            ],
            media: None,
            fit: Fit::Cover,
            frame: Prop::new(&[0., 0., 1., 0.]),
        }
    }
    pub fn media(id: Id) -> Self {
        Fill { kind: FillKind::Media, media: Some(id), ..Self::solid([1.; 4]) }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cap {
    #[default]
    Round,
    Butt,
    Square,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StrokeAlign {
    #[default]
    Center,
    Inside,
    Outside,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub on: bool,
    pub color: Prop,
    pub width: Prop,
    /// Guion, hueco y desfase (px).
    pub dash: Prop,
    #[serde(default)]
    pub cap: Cap,
    #[serde(default)]
    pub align: StrokeAlign,
}

impl Stroke {
    pub fn new(w: f64, c: [f64; 4]) -> Self {
        Stroke {
            on: true,
            color: Prop::new(&c),
            width: Prop::one(w),
            dash: Prop::new(&[0., 0., 0.]),
            cap: Cap::Round,
            align: StrokeAlign::Center,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Align {
    Left,
    #[default]
    Center,
    Right,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unit {
    #[default]
    Char,
    Word,
    Line,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Order {
    #[default]
    Forward,
    Backward,
    Center,
    Random,
}

/// Animador de texto: cada unidad va del estado desplazado al de reposo
/// a medida que `progress` recorre 0→100.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextAnim {
    pub on: bool,
    pub unit: Unit,
    pub order: Order,
    pub progress: Prop,
    /// Solapamiento entre unidades (0 = una por una, 100 = todas juntas).
    pub overlap: Prop,
    pub offset: Prop,
    pub rot: Prop,
    pub scale: Prop,
    pub alpha: Prop,
}

impl Default for TextAnim {
    fn default() -> Self {
        TextAnim {
            on: false,
            unit: Unit::Char,
            order: Order::Forward,
            progress: Prop::one(100.),
            overlap: Prop::one(40.),
            offset: Prop::new(&[0., 60.]),
            rot: Prop::one(0.),
            scale: Prop::one(100.),
            alpha: Prop::one(0.),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Text {
    pub text: String,
    pub font: String,
    pub weight: u16,
    pub italic: bool,
    pub align: Align,
    pub size: Prop,
    /// Separación entre letras, en milésimas de em.
    pub spacing: Prop,
    /// Interlineado, en porcentaje.
    pub leading: Prop,
    /// Ancho de caja para ajuste de línea; 0 = sin ajuste.
    pub wrap: Prop,
    /// Curvatura en grados (0 = recta).
    pub curve: Prop,
    #[serde(default)]
    pub anim: TextAnim,
}

impl Text {
    pub fn new(s: &str) -> Self {
        Text {
            text: s.into(),
            font: "Inter".into(),
            weight: 700,
            italic: false,
            align: Align::Center,
            size: Prop::one(120.),
            spacing: Prop::one(0.),
            leading: Prop::one(115.),
            wrap: Prop::one(0.),
            curve: Prop::one(0.),
            anim: TextAnim::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    pub kind: String,
    pub size: Prop,
    pub params: BTreeMap<String, Prop>,
}

impl Shape {
    pub fn new(kind: &str, w: f64, h: f64) -> Self {
        let params = shapes::def(kind)
            .map(|d| d.params.iter().map(|p| (p.id.to_string(), Prop::one(p.def))).collect())
            .unwrap_or_default();
        Shape { kind: kind.into(), size: Prop::new(&[w, h]), params }
    }
    pub fn path(&self, t: f64) -> Path {
        let s = self.size.at(t);
        shapes::build(&self.kind, s[0].max(0.01), s[1].max(0.01), &|k| {
            self.params.get(k).map_or(0., |p| p.f(t))
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub w: f64,
    pub h: f64,
    pub layers: Vec<Layer>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    /// Campo de visión vertical en grados.
    pub fov: Prop,
    /// Distancia de enfoque relativa al plano z=0 e intensidad del desenfoque.
    pub focus: Prop,
    pub blur: Prop,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Shape(Shape),
    Path { contours: Vec<Contour>, even_odd: bool },
    Text(Text),
    Group(Group),
    Audio { media: Id },
    Null,
    Camera(Camera),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Effect {
    pub id: Id,
    pub kind: String,
    pub on: bool,
    pub params: BTreeMap<String, Prop>,
    /// XML original de un efecto sin equivalente: se conserva al exportar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<String>,
}

/// Tiempo y sonido del medio que usa la capa.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    /// Punto de entrada en el medio (ms).
    pub start: f64,
    pub speed: f64,
    #[serde(default)]
    pub reverse: bool,
    #[serde(default)]
    pub looped: bool,
    /// Remapeo: si está animado, da el instante del medio (ms) y anula la velocidad.
    pub remap: Prop,
    pub volume: Prop,
    pub pan: Prop,
    pub fade_in: f64,
    pub fade_out: f64,
    #[serde(default)]
    pub mute: bool,
}

impl Default for Clip {
    fn default() -> Self {
        Clip {
            start: 0.,
            speed: 1.,
            reverse: false,
            looped: false,
            remap: Prop::one(0.),
            volume: Prop::one(1.),
            pan: Prop::one(0.),
            fade_in: 0.,
            fade_out: 0.,
            mute: false,
        }
    }
}

impl Clip {
    /// Instante del medio para un tiempo relativo a la capa.
    pub fn media_time(&self, t: f64, layer_dur: f64, media_dur: f64) -> f64 {
        if self.remap.animated() {
            return self.remap.f(t).clamp(0., media_dur.max(0.));
        }
        let u = if self.reverse { layer_dur - t } else { t };
        let m = self.start + u * self.speed;
        if self.looped && media_dur > self.start {
            self.start + (m - self.start).rem_euclid(media_dur - self.start)
        } else if media_dur > 0. {
            m.clamp(0., media_dur)
        } else {
            m.max(0.)
        }
    }
    pub fn gain(&self, t: f64, dur: f64) -> f64 {
        if self.mute {
            return 0.;
        }
        let i = if self.fade_in > 0. { (t / self.fade_in).clamp(0., 1.) } else { 1. };
        let o = if self.fade_out > 0. { ((dur - t) / self.fade_out).clamp(0., 1.) } else { 1. };
        self.volume.f(t).max(0.) * i * o
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: Id,
    pub name: String,
    pub start: f64,
    pub end: f64,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub tag: u8,
    pub kind: Kind,
    pub tf: Transform,
    pub fill: Fill,
    #[serde(default)]
    pub strokes: Vec<Stroke>,
    /// Recorte de trazado: inicio, fin y desfase (%).
    pub trim: Prop,
    #[serde(default)]
    pub effects: Vec<Effect>,
    #[serde(default)]
    pub blend: Blend,
    /// Recortar a la silueta de la capa inmediatamente inferior.
    #[serde(default)]
    pub clip_below: bool,
    #[serde(default)]
    pub parent: Option<Id>,
    /// Ángulo del obturador (0 = sin motion blur, 360 = fotograma completo).
    pub shutter: f64,
    #[serde(default)]
    pub clip: Clip,
    /// XML de origen no representable, para no perder datos al reexportar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<String>,
}

impl Layer {
    pub fn new(id: Id, name: &str, kind: Kind, x: f64, y: f64, start: f64, end: f64) -> Self {
        Layer {
            id,
            name: name.into(),
            start,
            end,
            hidden: false,
            locked: false,
            tag: 0,
            kind,
            tf: Transform::at(x, y),
            fill: Fill::solid([1.; 4]),
            strokes: vec![],
            trim: Prop::new(&[0., 100., 0.]),
            effects: vec![],
            blend: Blend::Normal,
            clip_below: false,
            parent: None,
            shutter: 0.,
            clip: Clip::default(),
            raw: None,
        }
    }
    pub fn dur(&self) -> f64 {
        self.end - self.start
    }
    pub fn active(&self, t: f64) -> bool {
        t >= self.start - 1e-6 && t < self.end - 1e-6
    }
    pub fn visual(&self) -> bool {
        !matches!(self.kind, Kind::Audio { .. } | Kind::Null | Kind::Camera(_))
    }
    /// Medio que alimenta la capa (relleno o audio).
    pub fn media(&self) -> Option<Id> {
        match (&self.kind, self.fill.kind) {
            (Kind::Audio { media }, _) => Some(*media),
            (Kind::Group(_), _) => None,
            (_, FillKind::Media) => self.fill.media,
            _ => None,
        }
    }
    /// Trazado local de la capa sin recorte (texto y grupos no tienen).
    pub fn path(&self, t: f64) -> Option<Path> {
        match &self.kind {
            Kind::Shape(s) => Some(s.path(t)),
            Kind::Path { contours, .. } => Some(Path::from_contours(contours)),
            _ => None,
        }
    }
    /// Visita todas las propiedades animables con su ruta estable.
    pub fn each_prop<'a>(&'a self, f: &mut dyn FnMut(String, &'a Prop)) {
        let t = &self.tf;
        for (k, p) in [
            ("tf.pos", &t.pos),
            ("tf.rot", &t.rot),
            ("tf.scale", &t.scale),
            ("tf.skew", &t.skew),
            ("tf.pivot", &t.pivot),
            ("tf.opacity", &t.opacity),
            ("fill.color", &self.fill.color),
            ("fill.g0", &self.fill.g0),
            ("fill.g1", &self.fill.g1),
            ("fill.frame", &self.fill.frame),
            ("trim", &self.trim),
            ("clip.remap", &self.clip.remap),
            ("clip.volume", &self.clip.volume),
            ("clip.pan", &self.clip.pan),
        ] {
            f(k.into(), p);
        }
        for (i, s) in self.fill.stops.iter().enumerate() {
            f(format!("fill.stop.{i}"), &s.color);
        }
        for (i, s) in self.strokes.iter().enumerate() {
            f(format!("stroke.{i}.color"), &s.color);
            f(format!("stroke.{i}.width"), &s.width);
            f(format!("stroke.{i}.dash"), &s.dash);
        }
        match &self.kind {
            Kind::Shape(s) => {
                f("shape.size".into(), &s.size);
                for (k, p) in &s.params {
                    f(format!("shape.{k}"), p);
                }
            }
            Kind::Text(x) => {
                let a = &x.anim;
                for (k, p) in [
                    ("text.size", &x.size),
                    ("text.spacing", &x.spacing),
                    ("text.leading", &x.leading),
                    ("text.wrap", &x.wrap),
                    ("text.curve", &x.curve),
                    ("ta.progress", &a.progress),
                    ("ta.overlap", &a.overlap),
                    ("ta.offset", &a.offset),
                    ("ta.rot", &a.rot),
                    ("ta.scale", &a.scale),
                    ("ta.alpha", &a.alpha),
                ] {
                    f(k.into(), p);
                }
            }
            Kind::Camera(c) => {
                f("cam.fov".into(), &c.fov);
                f("cam.focus".into(), &c.focus);
                f("cam.blur".into(), &c.blur);
            }
            _ => {}
        }
        for e in &self.effects {
            for (k, p) in &e.params {
                f(format!("fx.{}.{k}", e.id), p);
            }
        }
    }
    pub fn each_prop_mut(&mut self, f: &mut dyn FnMut(String, &mut Prop)) {
        let mut paths = vec![];
        self.each_prop(&mut |k, _| paths.push(k));
        for k in paths {
            if let Some(p) = self.prop_mut(&k) {
                f(k.clone(), p);
            }
        }
    }
    pub fn prop(&self, path: &str) -> Option<&Prop> {
        let mut r = None;
        self.each_prop(&mut |k, p| {
            if k == path {
                r = Some(p)
            }
        });
        r
    }
    pub fn prop_mut(&mut self, path: &str) -> Option<&mut Prop> {
        let (a, b) = path.split_once('.').unwrap_or((path, ""));
        Some(match (a, b) {
            ("tf", "pos") => &mut self.tf.pos,
            ("tf", "rot") => &mut self.tf.rot,
            ("tf", "scale") => &mut self.tf.scale,
            ("tf", "skew") => &mut self.tf.skew,
            ("tf", "pivot") => &mut self.tf.pivot,
            ("tf", "opacity") => &mut self.tf.opacity,
            ("fill", "color") => &mut self.fill.color,
            ("fill", "g0") => &mut self.fill.g0,
            ("fill", "g1") => &mut self.fill.g1,
            ("fill", "frame") => &mut self.fill.frame,
            ("fill", s) => {
                let i: usize = s.strip_prefix("stop.")?.parse().ok()?;
                &mut self.fill.stops.get_mut(i)?.color
            }
            ("trim", "") => &mut self.trim,
            ("clip", "remap") => &mut self.clip.remap,
            ("clip", "volume") => &mut self.clip.volume,
            ("clip", "pan") => &mut self.clip.pan,
            ("stroke", s) => {
                let (i, k) = s.split_once('.')?;
                let s = self.strokes.get_mut(i.parse::<usize>().ok()?)?;
                match k {
                    "color" => &mut s.color,
                    "width" => &mut s.width,
                    "dash" => &mut s.dash,
                    _ => return None,
                }
            }
            ("fx", s) => {
                let (i, k) = s.split_once('.')?;
                let i: Id = i.parse().ok()?;
                self.effects.iter_mut().find(|e| e.id == i)?.params.get_mut(k)?
            }
            (g, k) => match (&mut self.kind, g, k) {
                (Kind::Shape(s), "shape", "size") => &mut s.size,
                (Kind::Shape(s), "shape", k) => s.params.get_mut(k)?,
                (Kind::Text(x), "text", "size") => &mut x.size,
                (Kind::Text(x), "text", "spacing") => &mut x.spacing,
                (Kind::Text(x), "text", "leading") => &mut x.leading,
                (Kind::Text(x), "text", "wrap") => &mut x.wrap,
                (Kind::Text(x), "text", "curve") => &mut x.curve,
                (Kind::Text(x), "ta", "progress") => &mut x.anim.progress,
                (Kind::Text(x), "ta", "overlap") => &mut x.anim.overlap,
                (Kind::Text(x), "ta", "offset") => &mut x.anim.offset,
                (Kind::Text(x), "ta", "rot") => &mut x.anim.rot,
                (Kind::Text(x), "ta", "scale") => &mut x.anim.scale,
                (Kind::Text(x), "ta", "alpha") => &mut x.anim.alpha,
                (Kind::Camera(c), "cam", "fov") => &mut c.fov,
                (Kind::Camera(c), "cam", "focus") => &mut c.focus,
                (Kind::Camera(c), "cam", "blur") => &mut c.blur,
                _ => return None,
            },
        })
    }
    /// Instantes (relativos) con algún fotograma clave, ordenados y sin repetir.
    pub fn key_times(&self, filter: Option<&str>) -> Vec<f64> {
        let mut v = vec![];
        self.each_prop(&mut |k, p| {
            if filter.is_none_or(|f| k.starts_with(f)) {
                v.extend(p.keys.iter().map(|k| k.t))
            }
        });
        v.sort_by(f64::total_cmp);
        v.dedup_by(|a, b| (*a - *b).abs() < crate::anim::KEY_EPS);
        v
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaKind {
    Image,
    Video,
    Audio,
}

/// Referencia a un archivo guardado aparte (IndexedDB o paquete ZIP).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Media {
    pub id: Id,
    pub name: String,
    pub mime: String,
    pub kind: MediaKind,
    pub w: f64,
    pub h: f64,
    /// Duración en ms (0 en imágenes).
    pub dur: f64,
    pub audio: bool,
    #[serde(default)]
    pub missing: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub title: String,
    pub w: f64,
    pub h: f64,
    pub fps: f64,
    pub bg: [f64; 4],
    pub layers: Vec<Layer>,
    pub media: Vec<Media>,
    #[serde(default)]
    pub marks: Vec<f64>,
    pub next_id: Id,
    #[serde(default)]
    pub created: f64,
    #[serde(default)]
    pub modified: f64,
}

pub const MIN_DUR: f64 = 1.;

impl Project {
    pub fn new(id: &str, title: &str, w: f64, h: f64, fps: f64) -> Self {
        Project {
            id: id.into(),
            title: title.into(),
            w,
            h,
            fps,
            bg: [0., 0., 0., 1.],
            layers: vec![],
            media: vec![],
            marks: vec![],
            next_id: 1,
            created: 0.,
            modified: 0.,
        }
    }
    pub fn new_id(&mut self) -> Id {
        self.next_id += 1;
        self.next_id
    }
    pub fn frame(&self) -> f64 {
        1000. / self.fps.max(1.)
    }
    pub fn snap(&self, t: f64) -> f64 {
        (t / self.frame()).round() * self.frame()
    }
    pub fn dur(&self) -> f64 {
        self.layers.iter().map(|l| l.end).fold(0., f64::max)
    }
    pub fn media(&self, id: Id) -> Option<&Media> {
        self.media.iter().find(|m| m.id == id)
    }
    pub fn media_dur(&self, id: Option<Id>) -> f64 {
        id.and_then(|i| self.media(i)).map_or(0., |m| m.dur)
    }
}

/// Vista resuelta de una composición: matrices de mundo y de cámara.
pub struct Scene<'a> {
    pub layers: &'a [Layer],
    pub w: f64,
    pub h: f64,
}

impl<'a> Scene<'a> {
    pub fn world(&self, l: &Layer, t: f64) -> Mat4 {
        let mut m = l.tf.matrix_with(t - l.start, &motion::eval(l, t - l.start));
        let mut p = l.parent;
        // Límite de profundidad: protege ante ciclos en archivos importados.
        for _ in 0..32 {
            let Some(q) = p.and_then(|i| self.layers.iter().find(|x| x.id == i)) else { break };
            m = q.tf.matrix_with(t - q.start, &motion::eval(q, t - q.start)).mul(&m);
            p = q.parent;
        }
        m
    }
    pub fn camera(&self, t: f64) -> Option<&'a Layer> {
        self.layers
            .iter()
            .find(|l| !l.hidden && l.active(t) && matches!(l.kind, Kind::Camera(_)))
    }
    /// De mundo a píxeles de la composición (con perspectiva).
    pub fn view(&self, t: f64) -> Mat4 {
        let cam = self.camera(t);
        let fov = match cam.map(|c| (&c.kind, t - c.start)) {
            Some((Kind::Camera(c), lt)) => c.fov.f(lt).clamp(1., 170.),
            _ => 50.,
        };
        let f = self.h / 2. / (50f64 / 2.).to_radians().tan();
        let zoom = (25f64).to_radians().tan() / (fov / 2.).to_radians().tan();
        let v = match cam {
            Some(c) => self.world(c, t).inverse().unwrap_or_default(),
            None => Mat4::translate(-self.w / 2., -self.h / 2., 0.),
        };
        // La cámara en reposo está a distancia `f` del plano z=0.
        let mut p = Mat4::IDENTITY;
        p.0[11] = 1. / f;
        Mat4::translate(self.w / 2., self.h / 2., 0.)
            .mul(&p_mul(&p, zoom))
            .mul(&v)
    }
    /// Factor de desenfoque de cámara (px) para una capa.
    pub fn dof(&self, l: &Layer, t: f64) -> f64 {
        let Some((c, k)) = self.camera(t).and_then(|c| match &c.kind {
            Kind::Camera(k) => Some((c, k)),
            _ => None,
        }) else {
            return 0.;
        };
        let lt = t - c.start;
        let amt = k.blur.f(lt);
        if amt <= 0. {
            return 0.;
        }
        let inv = self.world(c, t).inverse().unwrap_or_default();
        let p = inv.mul(&self.world(l, t)).apply(0., 0., 0., 1.);
        ((p[2] - k.focus.f(lt)).abs() / self.h * amt).min(200.)
    }
}

/// Aplica el zoom a x,y sin alterar la división de perspectiva.
fn p_mul(p: &Mat4, zoom: f64) -> Mat4 {
    Mat4::scale(zoom, zoom, 1.).mul(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rutas_de_propiedades_coherentes() {
        let mut l = Layer::new(1, "a", Kind::Text(Text::new("x")), 0., 0., 0., 1000.);
        l.strokes.push(Stroke::new(3., [1.; 4]));
        let mut p = BTreeMap::new();
        p.insert("radius".to_string(), Prop::one(4.));
        l.effects.push(Effect { id: 9, kind: "x".into(), on: true, params: p, raw: None });
        let mut ks = vec![];
        l.each_prop(&mut |k, _| ks.push(k));
        for k in &ks {
            assert!(l.prop_mut(k).is_some(), "{k}");
        }
        for s in crate::shapes::SHAPES {
            let mut l = Layer::new(1, "a", Kind::Shape(Shape::new(s.id, 9., 9.)), 0., 0., 0., 1.);
            let mut ks = vec![];
            l.each_prop(&mut |k, _| ks.push(k));
            assert!(ks.iter().all(|k| l.prop_mut(k).is_some()));
        }
    }
    #[test]
    fn camara_en_reposo_es_identidad() {
        let mut ls = vec![Layer::new(1, "a", Kind::Null, 300., 200., 0., 1000.)];
        let chk = |ls: &[Layer], e: [f64; 2]| {
            let s = Scene { layers: ls, w: 1920., h: 1080. };
            let p = s.view(0.).mul(&s.world(&ls[0], 0.)).project(10., 5.).unwrap();
            assert!((p[0] - e[0]).abs() < 1e-6 && (p[1] - e[1]).abs() < 1e-6, "{p:?}");
        };
        chk(&ls, [310., 205.]);
        let cam = Camera { fov: Prop::one(50.), focus: Prop::one(0.), blur: Prop::one(0.) };
        ls.push(Layer::new(2, "c", Kind::Camera(cam), 960., 540., 0., 1000.));
        chk(&ls, [310., 205.]);
        ls[1].tf.pos.v[0] += 100.;
        chk(&ls, [210., 205.]);
    }
    #[test]
    fn tiempos_de_medio() {
        let mut c = Clip { start: 500., speed: 2., ..Default::default() };
        assert_eq!(c.media_time(1000., 4000., 10000.), 2500.);
        c.looped = true;
        assert_eq!(c.media_time(1000., 4000., 2000.), 1000.);
        c.looped = false;
        c.reverse = true;
        assert_eq!(c.media_time(0., 2000., 10000.), 4500.);
        c.fade_in = 100.;
        assert_eq!(c.gain(50., 1000.), 0.5);
    }
}
