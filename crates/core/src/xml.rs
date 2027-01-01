//! Interoperabilidad con proyectos XML de Alight Motion.
//!
//! El lector es tolerante: lo que no reconoce se conserva en crudo y se
//! vuelve a escribir al exportar. El formato no tiene especificación pública;
//! este módulo sigue la estructura observable de los archivos que comparten
//! los usuarios (`scene` → capas → `transform`, `fillColor`, `effect`…).

use crate::anim::{Ease, Key, Prop};
use crate::fx;
use crate::math::parse_color;
use crate::model::*;
use crate::path::Path;
use crate::shapes;
use roxmltree::{Document, Node};
use std::collections::BTreeMap;

#[derive(Default, Debug)]
pub struct Report {
    pub warnings: Vec<String>,
    /// Medios referenciados por el XML: (uri, id asignado).
    pub media: Vec<(String, Id)>,
}

impl Report {
    fn warn(&mut self, s: String) {
        if self.warnings.len() < 200 && !self.warnings.contains(&s) {
            self.warnings.push(s);
        }
    }
}

const PREFIX: &str = "com.vaiven.effects.";

/// Equivalencias por nombre: último tramo del identificador → efecto propio.
/// Los parámetros se emparejan por nombre y se ajustan por factor.
struct Map {
    key: &'static str,
    fx: &'static str,
    params: &'static [(&'static str, &'static str, f64)],
}
const MAPS: &[Map] = &[
    Map { key: "gaussianblur", fx: "blur_gauss", params: &[("strength", "radius", 100.), ("radius", "radius", 1.)] },
    Map { key: "boxblur", fx: "blur_gauss", params: &[("strength", "radius", 100.)] },
    Map { key: "directionalblur", fx: "blur_dir", params: &[("strength", "len", 200.), ("angle", "ang", 1.)] },
    Map { key: "zoomblur", fx: "blur_zoom", params: &[("strength", "amt", 100.)] },
    Map { key: "spinblur", fx: "blur_spin", params: &[("strength", "amt", 90.)] },
    Map { key: "lensblur", fx: "blur_lens", params: &[("strength", "radius", 60.), ("radius", "radius", 1.)] },
    Map { key: "sharpen", fx: "sharpen", params: &[("strength", "amt", 100.)] },
    Map { key: "chromakey", fx: "chroma", params: &[("keyColor", "col", 1.), ("color", "col", 1.), ("threshold", "tol", 100.), ("feather", "soft", 100.)] },
    Map { key: "lumakey", fx: "luma_key", params: &[("threshold", "thr", 100.), ("feather", "soft", 100.)] },
    Map { key: "brightnesscontrast", fx: "col_basic", params: &[("brightness", "bri", 100.), ("contrast", "con", 100.)] },
    Map { key: "exposure", fx: "col_expo", params: &[("exposure", "ev", 1.)] },
    Map { key: "huesaturation", fx: "col_hsl", params: &[("hue", "hue", 1.), ("saturation", "sat", 100.)] },
    Map { key: "invert", fx: "col_invert", params: &[("strength", "amt", 100.)] },
    Map { key: "gradientmap", fx: "col_grad", params: &[("color1", "c0", 1.), ("color2", "c2", 1.)] },
    Map { key: "glow", fx: "glow", params: &[("radius", "radius", 1.), ("strength", "amt", 100.), ("color", "tint", 1.)] },
    Map { key: "dropshadow", fx: "shadow", params: &[("color", "col", 1.), ("angle", "ang", 1.), ("distance", "dist", 1.), ("blur", "radius", 1.)] },
    Map { key: "longshadow", fx: "long_shadow", params: &[("color", "col", 1.), ("angle", "ang", 1.), ("length", "len", 1.)] },
    Map { key: "bevel", fx: "bevel", params: &[("angle", "ang", 1.), ("size", "w", 1.)] },
    Map { key: "shake", fx: "mv_shake", params: &[("frequency", "freq", 1.), ("magnitude", "dx", 1.)] },
    Map { key: "autoshake", fx: "mv_shake", params: &[("frequency", "freq", 1.), ("magnitude", "dx", 1.)] },
    Map { key: "oscillate", fx: "mv_sway", params: &[("frequency", "freq", 1.), ("magnitude", "dist", 1.), ("angle", "ang", 1.)] },
    Map { key: "spin", fx: "mv_spin", params: &[("speed", "rz", 360.)] },
    Map { key: "flicker", fx: "mv_blink", params: &[("frequency", "freq", 1.)] },
];

fn norm(id: &str) -> String {
    let last = id.rsplit('.').next().unwrap_or(id);
    let s: String = last.chars().filter(|c| c.is_ascii_alphabetic()).collect();
    s.to_ascii_lowercase()
}

fn num(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}
/// `#AARRGGBB` o `#RRGGBB`.
fn color(s: &str) -> Option<[f64; 4]> {
    let c = parse_color(s)?;
    Some(if s.trim().len() == 9 { [c[1], c[2], c[3], c[0]] } else { c })
}
fn color_out(c: &[f64; 4]) -> String {
    let b = |v: f64| (v.clamp(0., 1.) * 255.).round() as u8;
    format!("#{:02x}{:02x}{:02x}{:02x}", b(c[3]), b(c[0]), b(c[1]), b(c[2]))
}
fn value(s: &str, n: usize) -> Option<[f64; 4]> {
    if s.trim_start().starts_with('#') {
        return color(s);
    }
    if let "true" | "false" = s.trim() {
        return Some([(s.trim() == "true") as i32 as f64, 0., 0., 0.]);
    }
    let mut v = [0.; 4];
    let mut k = 0;
    for p in s.split([',', ' ']).filter(|p| !p.is_empty()).take(4) {
        v[k] = num(p)?;
        k += 1;
    }
    // Un solo número para un par (p. ej. escala uniforme).
    if k == 1 && n == 2 {
        v[1] = v[0];
    }
    (k > 0).then_some(v)
}

fn ease(s: Option<&str>) -> Ease {
    let Some(s) = s else { return Ease::Linear };
    let p: Vec<&str> = s.split([' ', ',', '(', ')']).filter(|x| !x.is_empty()).collect();
    let n = |i: usize, d: f64| p.get(i).and_then(|v| num(v)).unwrap_or(d);
    match p.first().map(|v| v.to_ascii_lowercase()).as_deref() {
        Some("cubicbezier") => Ease::Bezier(n(1, 0.42), n(2, 0.), n(3, 0.58), n(4, 1.)),
        Some("hold" | "step" | "none") => Ease::Hold,
        Some("steps") => Ease::Steps(n(1, 4.)),
        Some("bounce") => Ease::Bounce(n(1, 3.), n(2, 0.4)),
        Some("elastic" | "spring") => Ease::Elastic(n(1, 3.), n(2, 5.)),
        _ => Ease::Linear,
    }
}
fn ease_out(e: &Ease) -> String {
    match e {
        Ease::Linear => "linear".into(),
        Ease::Hold => "hold".into(),
        Ease::Bezier(a, b, c, d) => format!("cubicBezier {a} {b} {c} {d}"),
        Ease::Bounce(a, b) => format!("bounce {a} {b}"),
        Ease::Elastic(a, b) => format!("elastic {a} {b}"),
        Ease::Steps(a) => format!("steps {a}"),
    }
}

/// Lee `<x value="…"/>` o `<x><kf t v e/></x>`; `t` va de 0 a 1 en la capa.
fn prop(n: Node, dst: &mut Prop, dur: f64, k: f64) {
    let dim = dst.n as usize;
    let fix = |mut v: [f64; 4]| {
        v.iter_mut().for_each(|x| *x *= k);
        v
    };
    if let Some(v) = n.attribute("value").and_then(|v| value(v, dim)) {
        dst.v = fix(v);
    }
    let mut keys: Vec<Key> = n
        .children()
        .filter(|c| c.has_tag_name("kf"))
        .filter_map(|c| {
            Some(Key {
                t: num(c.attribute("t")?)? * dur,
                v: fix(value(c.attribute("v")?, dim)?),
                e: ease(c.attribute("e")),
            })
        })
        .collect();
    keys.sort_by(|a, b| a.t.total_cmp(&b.t));
    if let Some(f) = keys.first() {
        dst.v = f.v;
    }
    dst.keys = keys;
}

fn blend(s: &str) -> Option<Blend> {
    Some(match norm(s).as_str() {
        "normal" => Blend::Normal,
        "darken" => Blend::Darken,
        "multiply" => Blend::Multiply,
        "colorburn" => Blend::ColorBurn,
        "linearburn" => Blend::LinearBurn,
        "lighten" => Blend::Lighten,
        "screen" => Blend::Screen,
        "colordodge" => Blend::ColorDodge,
        "add" | "lineardodge" => Blend::Add,
        "overlay" => Blend::Overlay,
        "softlight" => Blend::SoftLight,
        "hardlight" => Blend::HardLight,
        "vividlight" => Blend::VividLight,
        "linearlight" => Blend::LinearLight,
        "pinlight" => Blend::PinLight,
        "hardmix" => Blend::HardMix,
        "difference" => Blend::Difference,
        "exclusion" => Blend::Exclusion,
        "subtract" => Blend::Subtract,
        "divide" => Blend::Divide,
        "hue" => Blend::Hue,
        "saturation" => Blend::Saturation,
        "color" => Blend::Color,
        "luminosity" => Blend::Luminosity,
        "mask" => Blend::Mask,
        "exclude" => Blend::Erase,
        _ => return None,
    })
}
fn blend_out(b: Blend) -> &'static str {
    match b {
        Blend::Normal => "normal",
        Blend::Darken => "darken",
        Blend::Multiply => "multiply",
        Blend::ColorBurn => "colorburn",
        Blend::LinearBurn => "linearburn",
        Blend::Lighten => "lighten",
        Blend::Screen => "screen",
        Blend::ColorDodge => "colordodge",
        Blend::Add => "add",
        Blend::Overlay => "overlay",
        Blend::SoftLight => "softlight",
        Blend::HardLight => "hardlight",
        Blend::VividLight => "vividlight",
        Blend::LinearLight => "linearlight",
        Blend::PinLight => "pinlight",
        Blend::HardMix => "hardmix",
        Blend::Difference => "difference",
        Blend::Exclusion => "exclusion",
        Blend::Subtract => "subtract",
        Blend::Divide => "divide",
        Blend::Hue => "hue",
        Blend::Saturation => "saturation",
        Blend::Color => "color",
        Blend::Luminosity => "luminosity",
        Blend::Mask | Blend::LumaMask => "mask",
        Blend::Erase | Blend::LumaErase => "exclude",
    }
}

struct Reader<'a> {
    src: &'a str,
    p: Project,
    rep: Report,
    uris: BTreeMap<String, Id>,
    /// El primer elemento del XML es la capa superior.
    first_on_top: bool,
}

/// Importa un XML. `first_on_top` indica el orden de apilado del archivo.
pub fn import(src: &str, id: &str, first_on_top: bool) -> Result<(Project, Report), String> {
    let doc = Document::parse(src).map_err(|e| format!("XML no válido: {e}"))?;
    let root = doc.root_element();
    let scene = if root.has_tag_name("scene") {
        root
    } else {
        root.descendants()
            .find(|n| n.has_tag_name("scene"))
            .ok_or("El archivo no contiene una escena (<scene>).")?
    };
    let a = |k: &str, d: f64| scene.attribute(k).and_then(num).unwrap_or(d);
    let p = Project::new(
        id,
        scene.attribute("title").filter(|t| !t.is_empty()).unwrap_or("Proyecto importado"),
        a("width", 1920.).clamp(16., 8192.),
        a("height", 1080.).clamp(16., 8192.),
        a("fps", 30.).clamp(1., 120.),
    );
    let mut r = Reader { src, p, rep: Report::default(), uris: BTreeMap::new(), first_on_top };
    if let Some(c) = scene.attribute("bgcolor").and_then(color) {
        r.p.bg = c;
    }
    r.p.layers = r.scene(scene, a("totalTime", 5000.).max(1.), 0);
    r.p.marks = scene
        .children()
        .filter(|n| n.has_tag_name("bookmark"))
        .filter_map(|n| n.attribute("t").and_then(num))
        .collect();
    r.rep.media = r.uris.into_iter().collect();
    Ok((r.p, r.rep))
}

impl Reader<'_> {
    fn media(&mut self, uri: &str, kind: MediaKind, dur: f64) -> Id {
        if let Some(i) = self.uris.get(uri) {
            return *i;
        }
        let id = self.p.new_id();
        let name = uri.rsplit(['/', '\\']).next().unwrap_or(uri).to_string();
        let mime = match kind {
            MediaKind::Image => "image/*",
            MediaKind::Video => "video/*",
            MediaKind::Audio => "audio/*",
        };
        self.p.media.push(Media {
            id,
            name,
            mime: mime.into(),
            kind,
            w: self.p.w,
            h: self.p.h,
            dur,
            audio: kind != MediaKind::Image,
            missing: true,
        });
        self.uris.insert(uri.into(), id);
        id
    }

    fn scene(&mut self, n: Node, total: f64, depth: usize) -> Vec<Layer> {
        let mut out = vec![];
        let mut ids: Vec<(String, Id)> = vec![];
        let mut parents: Vec<(Id, String)> = vec![];
        for e in n.children().filter(|c| c.is_element()) {
            let Some(l) = self.layer(e, total, depth) else { continue };
            if let Some(i) = e.attribute("id") {
                ids.push((i.into(), l.id));
            }
            if let Some(q) = e.attribute("parent") {
                parents.push((l.id, q.into()));
            }
            out.push(l);
        }
        for (c, q) in parents {
            match ids.iter().find(|i| i.0 == q) {
                Some((_, pid)) if crate::edit::can_parent(&out, c, *pid) => {
                    if let Some(l) = crate::edit::find_mut(&mut out, c) {
                        l.parent = Some(*pid);
                    }
                }
                _ => self.rep.warn("Un vínculo entre capas no se pudo resolver".into()),
            }
        }
        if !self.first_on_top {
            out.reverse();
        }
        out
    }

    fn layer(&mut self, e: Node, total: f64, depth: usize) -> Option<Layer> {
        let tag = e.tag_name().name();
        let at = |k: &str| e.attribute(k);
        let f = |k: &str, d: f64| at(k).and_then(num).unwrap_or(d);
        let start = f("startTime", 0.).max(0.);
        let end = f("endTime", total).max(start + 1.);
        let dur = end - start;
        let id = self.p.new_id();
        let (w, h) = (self.p.w, self.p.h);
        let mut raw = None;
        let kind = match tag {
            "shape" | "image" | "video" => self.shape(e, dur),
            "drawing" | "path" => Kind::Path { contours: vec![], even_odd: false },
            "text" => self.text(e, dur),
            "embedScene" | "group" => {
                let s = e.children().find(|c| c.has_tag_name("scene"))?;
                let g = |k: &str, d: f64| s.attribute(k).and_then(num).unwrap_or(d);
                let layers = if depth < 24 { self.scene(s, g("totalTime", dur), depth + 1) } else { vec![] };
                Kind::Group(Group { w: g("width", w).clamp(1., 8192.), h: g("height", h).clamp(1., 8192.), layers })
            }
            "audio" => {
                let uri = at("src").or(at("uri")).unwrap_or("audio").to_string();
                Kind::Audio { media: self.media(&uri, MediaKind::Audio, f("mediaDuration", dur)) }
            }
            "nullObj" | "null" => Kind::Null,
            "camera" => Kind::Camera(Camera { fov: Prop::one(f("fov", 50.)), focus: Prop::one(0.), blur: Prop::one(0.) }),
            "bookmark" | "metadata" => return None,
            _ => {
                self.rep.warn(format!("Elemento <{tag}> no compatible: se conserva sin mostrarse"));
                raw = Some(self.src[e.range()].to_string());
                Kind::Null
            }
        };
        let mut l = Layer::new(id, at("label").unwrap_or(""), kind, w / 2., h / 2., start, end);
        l.raw = raw;
        if l.name.is_empty() {
            l.name = match &l.kind {
                Kind::Text(t) => t.text.lines().next().unwrap_or("Texto").chars().take(24).collect(),
                Kind::Group(_) => "Grupo".into(),
                Kind::Audio { .. } => "Audio".into(),
                Kind::Null => "Nulo".into(),
                Kind::Camera(_) => "Cámara".into(),
                _ => "Capa".into(),
            };
        }
        l.hidden = at("hidden") == Some("true");
        l.clip.start = f("inTime", 0.).max(0.);
        l.clip.speed = f("speed", 1.).clamp(0.05, 50.);
        l.clip.looped = at("loop") == Some("true");
        l.clip.mute = at("mute") == Some("true");
        if let Some(b) = at("blending").or(at("blendMode")) {
            match blend(b) {
                Some(b) => l.blend = b,
                None => self.rep.warn(format!("Modo de fusión «{b}» no reconocido")),
            }
        }
        match at("fillType") {
            Some("none") => l.fill.kind = FillKind::None,
            Some("gradient") => l.fill.kind = FillKind::Linear,
            _ => {}
        }
        let vid = at("fillVideo").map(|u| (u, MediaKind::Video));
        let img = at("fillImage").map(|u| (u, MediaKind::Image));
        let own = (tag == "image" || tag == "video")
            .then(|| at("src").map(|u| (u, if tag == "image" { MediaKind::Image } else { MediaKind::Video })))
            .flatten();
        if let Some((u, k)) = vid.or(img).or(own).filter(|(u, _)| !u.is_empty()) {
            let d = if k == MediaKind::Video { l.clip.start + dur * l.clip.speed } else { 0. };
            l.fill = Fill::media(self.media(u, k, d));
            l.fill.fit = match at("mediaFillMode") {
                Some("fit") => Fit::Contain,
                Some("stretch") => Fit::Stretch,
                _ => Fit::Cover,
            };
        }
        for c in e.children().filter(|c| c.is_element()) {
            match c.tag_name().name() {
                "transform" => self.transform(c, &mut l.tf, dur),
                "fillColor" => prop(c, &mut l.fill.color, dur, 1.),
                "gradient" => self.gradient(c, &mut l, dur),
                "stroke" | "border" => {
                    let mut s = Stroke::new(c.attribute("size").or(c.attribute("width")).and_then(num).unwrap_or(4.), [1.; 4]);
                    for q in c.children().filter(|q| q.is_element()) {
                        match q.tag_name().name() {
                            "color" => prop(q, &mut s.color, dur, 1.),
                            "size" | "width" => prop(q, &mut s.width, dur, 1.),
                            _ => {}
                        }
                    }
                    if let Some(v) = c.attribute("color").and_then(color) {
                        s.color.v = v;
                    }
                    s.align = match c.attribute("align").or(c.attribute("direction")) {
                        Some("inside") => StrokeAlign::Inside,
                        Some("outside") => StrokeAlign::Outside,
                        _ => StrokeAlign::Center,
                    };
                    l.strokes.push(s);
                }
                "path" => {
                    if let Some(p) = c.attribute("d").or(c.text()).and_then(Path::from_svg) {
                        l.kind = Kind::Path { contours: p.to_contours(), even_odd: false };
                    } else {
                        self.rep.warn("Un trazado vectorial no se pudo leer".into());
                    }
                }
                "volume" => prop(c, &mut l.clip.volume, dur, 1.),
                "effect" => self.effect(c, &mut l, dur),
                _ => {}
            }
        }
        Some(l)
    }

    fn transform(&mut self, n: Node, tf: &mut Transform, dur: f64) {
        for c in n.children().filter(|c| c.is_element()) {
            match c.tag_name().name() {
                "location" | "position" => prop(c, &mut tf.pos, dur, 1.),
                "scale" => prop(c, &mut tf.scale, dur, 1.),
                "rotation" => {
                    let mut r = Prop::one(0.);
                    prop(c, &mut r, dur, 1.);
                    tf.rot.v = [0., 0., r.v[0], 0.];
                    tf.rot.keys =
                        r.keys.iter().map(|k| Key { v: [0., 0., k.v[0], 0.], ..*k }).collect();
                }
                "opacity" => prop(c, &mut tf.opacity, dur, 1.),
                "pivot" => prop(c, &mut tf.pivot, dur, 1.),
                "skew" => prop(c, &mut tf.skew, dur, 1.),
                o => self.rep.warn(format!("Transformación «{o}» ignorada")),
            }
        }
    }

    fn gradient(&mut self, n: Node, l: &mut Layer, dur: f64) {
        l.fill.kind = match n.attribute("type") {
            Some("radial") => FillKind::Radial,
            Some("sweep" | "angular") => FillKind::Sweep,
            _ => FillKind::Linear,
        };
        for c in n.children().filter(|c| c.is_element()) {
            match c.tag_name().name() {
                "startColor" => prop(c, &mut l.fill.stops[0].color, dur, 1.),
                "endColor" => prop(c, &mut l.fill.stops[1].color, dur, 1.),
                "start" => prop(c, &mut l.fill.g0, dur, 1.),
                "end" => prop(c, &mut l.fill.g1, dur, 1.),
                _ => {}
            }
        }
    }

    fn shape(&mut self, e: Node, dur: f64) -> Kind {
        let s = e.attribute("s").unwrap_or(".rect").trim_start_matches('.');
        let kind = match norm(s).as_str() {
            "rect" | "roundrect" | "roundedrect" | "square" => "rect",
            "circle" | "oval" | "ellipse" => "ellipse",
            "ngon" | "polygon" | "hexagon" => "poly",
            "star" => "star",
            "triangle" => "tri",
            "ring" => "ring",
            "pie" => "pie",
            "cross" | "plus" => "cross",
            "heart" => "heart",
            "arrow" => "arrow",
            "line" => "line",
            o => match shapes::def(s) {
                Some(d) => d.id,
                None => {
                    self.rep.warn(format!("Figura «{o}» aproximada con un rectángulo"));
                    "rect"
                }
            },
        };
        let media = e.attribute("fillImage").or(e.attribute("fillVideo")).is_some();
        let (w, h) = if media { (self.p.w, self.p.h) } else { (400., 400.) };
        let mut sh = Shape::new(kind, w, h);
        for c in e.children().filter(|c| c.has_tag_name("property")) {
            let Some(name) = c.attribute("name") else { continue };
            match name {
                "size" => prop(c, &mut sh.size, dur, 1.),
                "radius" if matches!(kind, "ellipse" | "star" | "poly") => {
                    let mut r = Prop::new(&[0., 0.]);
                    prop(c, &mut r, dur, 2.);
                    sh.size = r;
                }
                _ => {
                    let k = match name {
                        "radius" | "cornerRadius" | "roundness" => "r",
                        "points" | "sides" => "n",
                        k => k,
                    };
                    if let Some(p) = sh.params.get_mut(k) {
                        prop(c, p, dur, 1.);
                    }
                }
            }
        }
        Kind::Shape(sh)
    }

    fn text(&mut self, e: Node, dur: f64) -> Kind {
        let body = e
            .children()
            .find(|c| c.has_tag_name("content"))
            .and_then(|c| c.text())
            .or(e.attribute("text"))
            .unwrap_or("Texto");
        let mut t = Text::new(body);
        t.size.v[0] = e.attribute("size").and_then(num).unwrap_or(60.).clamp(1., 4000.);
        t.wrap.v[0] = e.attribute("wrapWidth").and_then(num).unwrap_or(0.).max(0.);
        t.align = match e.attribute("align") {
            Some("left" | "start") => Align::Left,
            Some("right" | "end") => Align::Right,
            _ => Align::Center,
        };
        if let Some(f) = e.attribute("font") {
            // Nombre de familia y peso dentro de un identificador compuesto.
            let b = f.rsplit(['/', ':']).next().unwrap_or(f);
            let b = b.split('?').next().unwrap_or(b).trim_end_matches(".ttf").trim_end_matches(".otf");
            let mut it = b.split('-');
            t.font = it.next().unwrap_or("Inter").replace(['+', '_'], " ");
            let style = it.next().unwrap_or("").to_ascii_lowercase();
            t.italic = style.contains("italic");
            t.weight = [("thin", 100), ("extralight", 200), ("light", 300), ("medium", 500), ("semibold", 600), ("extrabold", 800), ("black", 900), ("bold", 700)]
                .iter()
                .find(|w| style.contains(w.0))
                .map_or(400, |w| w.1);
        }
        for c in e.children().filter(|c| c.has_tag_name("property")) {
            match c.attribute("name") {
                Some("size") => prop(c, &mut t.size, dur, 1.),
                Some("letterSpacing") => prop(c, &mut t.spacing, dur, 1000.),
                _ => {}
            }
        }
        Kind::Text(t)
    }

    fn effect(&mut self, n: Node, l: &mut Layer, dur: f64) {
        let id = n.attribute("id").unwrap_or("");
        let on = n.attribute("hidden") != Some("true");
        let eid = self.p.new_id();
        let props = || n.children().filter(|c| c.has_tag_name("property"));
        // Efectos propios exportados antes.
        if let Some(mut e) = id.strip_prefix(PREFIX).and_then(|k| fx::create(eid, k)) {
            e.on = on;
            for c in props() {
                if let Some(p) = c.attribute("name").and_then(|k| e.params.get_mut(k)) {
                    prop(c, p, dur, 1.);
                }
            }
            l.effects.push(e);
            return;
        }
        let key = norm(id);
        if key == "motionblur" {
            l.shutter = 180.;
            return;
        }
        let m = MAPS.iter().find(|m| m.key == key);
        if let Some((m, mut e)) = m.and_then(|m| Some((m, fx::create(eid, m.fx)?))) {
            e.on = on;
            for c in props() {
                let Some(name) = c.attribute("name") else { continue };
                if let Some((_, to, k)) = m.params.iter().find(|p| p.0.eq_ignore_ascii_case(name)) {
                    if let Some(p) = e.params.get_mut(*to) {
                        prop(c, p, dur, *k);
                    }
                }
            }
            self.rep.warn(format!("Efecto «{key}» convertido de forma aproximada"));
            e.raw = None;
            l.effects.push(e);
        } else {
            self.rep.warn(format!("Efecto «{key}» sin equivalente: se conserva en el archivo"));
            l.effects.push(Effect {
                id: eid,
                kind: format!("?{id}"),
                on: false,
                params: BTreeMap::new(),
                raw: Some(self.src[n.range()].to_string()),
            });
        }
    }
}

// ---------------------------------------------------------------- escritura

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o += "&amp;",
            '<' => o += "&lt;",
            '>' => o += "&gt;",
            '"' => o += "&quot;",
            '\n' => o += "&#10;",
            c if (c as u32) < 32 && c != '\t' => {}
            c => o.push(c),
        }
    }
    o
}

struct Writer<'a> {
    o: String,
    uri: &'a dyn Fn(&Media) -> String,
    p: &'a Project,
}

/// Exporta el proyecto. `uri` asigna a cada medio su ruta en el paquete.
pub fn export(p: &Project, uri: &dyn Fn(&Media) -> String) -> String {
    let mut w = Writer { o: String::from("<?xml version='1.0' encoding='UTF-8' standalone='yes' ?>\n"), uri, p };
    w.scene(&p.title, p.w, p.h, p.dur(), Some(p.bg), &p.layers, true);
    w.o
}

impl Writer<'_> {
    #[allow(clippy::too_many_arguments)]
    fn scene(&mut self, title: &str, w: f64, h: f64, dur: f64, bg: Option<[f64; 4]>, ls: &[Layer], root: bool) {
        self.o += &format!(
            "<scene title=\"{}\" width=\"{w}\" height=\"{h}\" exportWidth=\"{w}\" exportHeight=\"{h}\" bgcolor=\"{}\" totalTime=\"{}\" fps=\"{}\">\n",
            esc(title),
            color_out(&bg.unwrap_or([0.; 4])),
            dur.round(),
            self.p.fps
        );
        for l in ls {
            self.layer(l);
        }
        if root {
            for m in &self.p.marks {
                self.o += &format!("<bookmark t=\"{}\" />\n", m.round());
            }
        }
        self.o += "</scene>\n";
    }

    fn val(p: &Prop, v: &[f64; 4], col: bool) -> String {
        if col {
            return color_out(v);
        }
        v[..p.n as usize].iter().map(|x| format!("{x:.6}")).collect::<Vec<_>>().join(",")
    }
    fn prop(&mut self, tag: &str, attrs: &str, p: &Prop, dur: f64, col: bool) {
        if p.keys.is_empty() {
            self.o += &format!("<{tag}{attrs} value=\"{}\" />\n", Self::val(p, &p.v, col));
            return;
        }
        self.o += &format!("<{tag}{attrs}>\n");
        for k in &p.keys {
            self.o += &format!(
                "<kf t=\"{:.6}\" v=\"{}\" e=\"{}\" />\n",
                k.t / dur.max(1.),
                Self::val(p, &k.v, col),
                ease_out(&k.e)
            );
        }
        self.o += &format!("</{tag}>\n");
    }

    fn layer(&mut self, l: &Layer) {
        if let Some(r) = &l.raw {
            self.o += r;
            self.o.push('\n');
            return;
        }
        let dur = l.dur();
        let mut a = format!(
            " id=\"{}\" label=\"{}\" startTime=\"{}\" endTime=\"{}\"",
            l.id,
            esc(&l.name),
            l.start.round(),
            l.end.round()
        );
        if let Some(q) = l.parent {
            a += &format!(" parent=\"{q}\"");
        }
        if l.hidden {
            a += " hidden=\"true\"";
        }
        if l.blend != Blend::Normal {
            a += &format!(" blending=\"{}\"", blend_out(l.blend));
        }
        if let Some(m) = l.media().and_then(|i| self.p.media(i)) {
            let u = esc(&(self.uri)(m));
            let fit = match l.fill.fit {
                Fit::Cover => "fill",
                Fit::Contain => "fit",
                Fit::Stretch => "stretch",
            };
            a += &match (&l.kind, m.kind) {
                (Kind::Audio { .. }, _) => format!(" src=\"{u}\""),
                (_, MediaKind::Image) => format!(" fillType=\"media\" fillImage=\"{u}\" mediaFillMode=\"{fit}\""),
                _ => format!(" fillType=\"media\" fillVideo=\"{u}\" mediaFillMode=\"{fit}\""),
            };
            a += &format!(" inTime=\"{}\" speed=\"{}\"", l.clip.start.round(), l.clip.speed);
            if l.clip.looped {
                a += " loop=\"true\"";
            }
            if l.clip.mute {
                a += " mute=\"true\"";
            }
        } else {
            a += match l.fill.kind {
                FillKind::None => " fillType=\"none\"",
                FillKind::Linear | FillKind::Radial | FillKind::Sweep => " fillType=\"gradient\"",
                _ => " fillType=\"color\"",
            };
        }
        let tag = match &l.kind {
            Kind::Shape(s) => {
                a += &format!(" s=\".{}\"", s.kind);
                "shape"
            }
            Kind::Path { .. } => "shape",
            Kind::Text(t) => {
                let al = match t.align {
                    Align::Left => "left",
                    Align::Center => "center",
                    Align::Right => "right",
                };
                let st = match t.weight {
                    0..=150 => "Thin",
                    151..=250 => "ExtraLight",
                    251..=350 => "Light",
                    351..=450 => "Regular",
                    451..=550 => "Medium",
                    551..=650 => "SemiBold",
                    651..=750 => "Bold",
                    751..=850 => "ExtraBold",
                    _ => "Black",
                };
                a += &format!(
                    " align=\"{al}\" size=\"{}\" wrapWidth=\"{}\" font=\"{}-{st}{}\"",
                    t.size.at(0.)[0],
                    t.wrap.v[0],
                    esc(&t.font.replace(' ', "_")),
                    if t.italic { "Italic" } else { "" }
                );
                "text"
            }
            Kind::Group(_) => "embedScene",
            Kind::Audio { .. } => "audio",
            Kind::Null => "nullObj",
            Kind::Camera(c) => {
                a += &format!(" fov=\"{}\"", c.fov.v[0]);
                "camera"
            }
        };
        self.o += &format!("<{tag}{a}>\n<transform>\n");
        let t = &l.tf;
        self.prop("location", "", &t.pos, dur, false);
        self.prop("pivot", "", &t.pivot, dur, false);
        self.prop("scale", "", &t.scale, dur, false);
        let mut r = Prop::one(t.rot.v[2]);
        r.keys = t.rot.keys.iter().map(|k| Key { v: [k.v[2], 0., 0., 0.], ..*k }).collect();
        self.prop("rotation", "", &r, dur, false);
        self.prop("skew", "", &t.skew, dur, false);
        self.prop("opacity", "", &t.opacity, dur, false);
        self.o += "</transform>\n";
        match &l.kind {
            Kind::Shape(s) => {
                self.prop("property", " name=\"size\" type=\"vec2\"", &s.size, dur, false);
                for (k, p) in &s.params {
                    self.prop("property", &format!(" name=\"{k}\" type=\"float\""), p, dur, false);
                }
            }
            Kind::Path { contours, .. } => {
                let d = Path::from_contours(contours).to_svg();
                self.o += &format!("<path d=\"{d}\" />\n");
            }
            Kind::Text(x) => {
                self.o += &format!("<content>{}</content>\n", esc(&x.text));
                if x.size.animated() {
                    self.prop("property", " name=\"size\" type=\"float\"", &x.size, dur, false);
                }
            }
            Kind::Group(g) => {
                self.scene(&l.name, g.w, g.h, dur, None, &g.layers, false);
            }
            _ => {}
        }
        match l.fill.kind {
            FillKind::Solid => self.prop("fillColor", "", &l.fill.color, dur, true),
            FillKind::Linear | FillKind::Radial | FillKind::Sweep => {
                let k = match l.fill.kind {
                    FillKind::Radial => "radial",
                    FillKind::Sweep => "sweep",
                    _ => "linear",
                };
                self.o += &format!("<gradient type=\"{k}\">\n");
                if let (Some(a), Some(b)) = (l.fill.stops.first(), l.fill.stops.last()) {
                    self.prop("startColor", "", &a.color, dur, true);
                    self.prop("endColor", "", &b.color, dur, true);
                }
                self.prop("start", "", &l.fill.g0, dur, false);
                self.prop("end", "", &l.fill.g1, dur, false);
                self.o += "</gradient>\n";
            }
            _ => {}
        }
        for s in l.strokes.iter().filter(|s| s.on) {
            let al = match s.align {
                StrokeAlign::Center => "center",
                StrokeAlign::Inside => "inside",
                StrokeAlign::Outside => "outside",
            };
            self.o += &format!("<stroke align=\"{al}\">\n");
            self.prop("color", "", &s.color, dur, true);
            self.prop("size", "", &s.width, dur, false);
            self.o += "</stroke>\n";
        }
        if l.media().is_some() {
            self.prop("volume", "", &l.clip.volume, dur, false);
        }
        if l.shutter > 0. {
            self.o += "<effect id=\"com.alightcreative.effects.motionblur\" />\n";
        }
        for e in &l.effects {
            if let Some(r) = &e.raw {
                self.o += r;
                self.o.push('\n');
                continue;
            }
            let Some(d) = fx::get(&e.kind) else { continue };
            let hid = if e.on { "" } else { " hidden=\"true\"" };
            self.o += &format!("<effect id=\"{PREFIX}{}\"{hid}>\n", e.kind);
            for q in &d.params {
                if let Some(p) = e.params.get(q.id) {
                    let col = q.kind == fx::PKind::Color;
                    let ty = if col { "color" } else if q.dim() == 2 { "vec2" } else { "float" };
                    self.prop("property", &format!(" name=\"{}\" type=\"{ty}\"", q.id), p, dur, col);
                }
            }
            self.o += "</effect>\n";
        }
        self.o += &format!("</{tag}>\n");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SRC: &str = r##"<?xml version='1.0' encoding='UTF-8'?>
<scene title="Prueba &amp; más" width="1080" height="1920" bgcolor="#ff102030" totalTime="4000" fps="60">
 <shape id="7" label="Estrella" startTime="500" endTime="2500" fillType="color" s=".star" parent="9" blending="screen">
  <transform>
   <location><kf t="0.0" v="10,20,0" e="cubicBezier 0.1 0.2 0.3 1.0"/><kf t="1.0" v="110,20,0"/></location>
   <scale value="2"/><rotation value="45"/><opacity value="0.5"/>
  </transform>
  <fillColor value="#80ff0000"/>
  <effect id="com.alightcreative.effects.gaussianblur"><property name="strength" type="float" value="0.25"/></effect>
  <effect id="com.ejemplo.desconocido"><property name="zeta" type="float" value="3"/></effect>
 </shape>
 <nullObj id="9" label="N" startTime="0" endTime="4000"><transform><location value="5,5,0"/></transform></nullObj>
 <shape id="3" fillType="media" fillVideo="content://x/clip.mp4" inTime="250" s=".rect"/>
 <text id="4" size="80" align="right" font="am:Roboto-BoldItalic.ttf"><content>Hola
mundo</content></text>
 <raro id="5"><hijo/></raro>
 <embedScene id="6" label="G" startTime="0" endTime="1000"><scene width="300" height="200" totalTime="1000"><shape s=".circle"/></scene></embedScene>
 <bookmark t="1200"/>
</scene>"##;
    #[test]
    fn importa_y_reexporta_sin_perdidas() {
        let (p, r) = import(SRC, "x", true).unwrap();
        assert_eq!((p.title.as_str(), p.w, p.h, p.fps), ("Prueba & más", 1080., 1920., 60.));
        assert_eq!(p.layers.len(), 6);
        let s = &p.layers[0];
        assert_eq!(s.parent, Some(p.layers[1].id));
        assert_eq!(s.blend, Blend::Screen);
        assert_eq!(s.tf.pos.keys[1].t, 2000.);
        assert_eq!(s.tf.pos.keys[0].e, Ease::Bezier(0.1, 0.2, 0.3, 1.));
        assert_eq!(s.tf.scale.v[1], 2.);
        assert!((s.fill.color.v[3] - 128. / 255.).abs() < 1e-9);
        assert_eq!(s.effects[0].params["radius"].v[0], 25.);
        assert!(s.effects[1].raw.as_ref().unwrap().contains("zeta"));
        assert_eq!(r.media.len(), 1);
        assert_eq!(p.layers[2].clip.start, 250.);
        assert!(matches!(&p.layers[3].kind, Kind::Text(t) if t.weight == 700 && t.italic && t.font == "Roboto" && t.text == "Hola\nmundo"));
        let out = export(&p, &|m| m.name.clone());
        let (q, _) = import(&out, "x", true).unwrap();
        assert!(out.contains("<hijo/>") && out.contains("com.ejemplo.desconocido"));
        assert_eq!(q.layers.len(), 6);
        assert_eq!(q.layers[0].tf, s.tf);
        assert_eq!(q.layers[0].effects[0].params, s.effects[0].params);
        assert_eq!(q.marks, vec![1200.]);
        assert!(matches!(&q.layers[5].kind, Kind::Group(g) if g.w == 300. && g.layers.len() == 1));
    }
    #[test]
    fn todas_las_figuras_y_efectos_van_y_vuelven() {
        let mut p = Project::new("a", "A", 100., 100., 30.);
        for s in shapes::SHAPES {
            let id = p.new_id();
            p.layers.push(Layer::new(id, s.name, Kind::Shape(Shape::new(s.id, 50., 40.)), 1., 2., 0., 1000.));
        }
        for d in fx::all() {
            let id = p.new_id();
            p.layers[0].effects.push(fx::create(id, d.id).unwrap());
        }
        let (q, _) = import(&export(&p, &|m| m.name.clone()), "a", true).unwrap();
        for (a, b) in p.layers.iter().zip(&q.layers) {
            assert_eq!(a.kind, b.kind);
        }
        for (a, b) in p.layers[0].effects.iter().zip(&q.layers[0].effects) {
            assert_eq!(a.kind, b.kind);
            for (k, v) in &a.params {
                let w = &b.params[k];
                assert!(v.v.iter().zip(&w.v).all(|(x, y)| (x - y).abs() < 0.003), "{}.{k}", a.kind);
            }
        }
    }
    #[test]
    fn rechaza_basura() {
        assert!(import("<a/>", "x", true).is_err());
        assert!(import("no xml", "x", true).is_err());
    }
}
