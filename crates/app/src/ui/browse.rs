//! Menú para añadir capas y explorador de efectos con miniaturas en vivo.

use crate::dom::*;
use crate::state::*;
use crate::ui::*;
use std::cell::RefCell;
use std::collections::HashMap;
use vaiven_core::fx::{self, FxDef};
use vaiven_render::Quality;
use web_sys::ImageData;

pub fn add_menu() {
    let (b, root) = sheet("Añadir", "side");
    let r = root.clone();
    let item = move |ic: &str, l: &str, mut f: Box<dyn FnMut()>| {
        let r = r.clone();
        el("button", "tile").attr("type", "button").kid(&icon(ic)).kid(&span("", l)).click(move || {
            r.remove();
            f()
        })
    };
    let files = |acc: &'static str| Box::new(move || pick_files(acc, true, |v| spawn(import_files(v)))) as Box<dyn FnMut()>;
    let g = div("tiles").kids(&[
        item("image", "Imagen", files("image/*")),
        item("video", "Video", files("video/*,.mkv,.mov")),
        item("music", "Audio", files("audio/*,video/*")),
        item("text", "Texto", Box::new(|| {
            app(|a| {
                let sz = (a.scene().w.min(a.scene().h) / 8.).round();
                add_layer(a, "Texto", Kind::Text(Text::new("Tu texto")), 3000., |l| {
                    if let Kind::Text(t) = &mut l.kind {
                        t.size.v[0] = sz;
                    }
                });
                a.tab = "text".into();
            });
            use_font("Inter".into());
        })),
        item("draw", "Dibujo libre", Box::new(|| app(|a| stage::set_tool(a, Tool::Draw)))),
        item("pen", "Pluma", Box::new(|| app(|a| stage::set_tool(a, Tool::Pen)))),
        item("null", "Nulo", Box::new(|| app(|a| {
            add_layer(a, "Nulo", Kind::Null, 3000., |_| {});
        }))),
        item("camera", "Cámara", Box::new(|| app(|a| {
            let d = a.dur().max(3000.);
            let c = Camera { fov: Prop::one(50.), focus: Prop::one(0.), blur: Prop::one(0.) };
            let id = add_layer(a, "Cámara", Kind::Camera(c), d, |_| {});
            a.edit(|p, path| {
                let v = edit::layers_mut(p, path);
                edit::reorder(v, id, 0);
                if let Some(l) = edit::find_mut(v, id) {
                    l.start = 0.;
                    l.end = d;
                }
            });
        }))),
        item("adjust", "Capa de ajuste", Box::new(|| app(|a| {
            let (w, h) = (a.scene().w, a.scene().h);
            let d = a.dur().max(1000.);
            let t = a.local();
            add_layer(a, "Ajuste", Kind::Shape(Shape::new("rect", w, h)), (d - t).max(1000.), |l| l.fill.kind = FillKind::Backdrop);
            a.tab = "fx".into();
        }))),
    ]);
    let mut s = div("tiles shapes");
    for d in shapes::SHAPES {
        let r = root.clone();
        let pr = |k: &str| d.params.iter().find(|p| p.id == k).map_or(0., |p| if k == "r" { 0. } else { p.def });
        let p = shapes::build(d.id, 34., if matches!(d.id, "line" | "wave" | "arrow") { 18. } else { 30. }, &pr);
        let ic = span("ico", "");
        ic.0.set_inner_html(&format!(
            "<svg viewBox='-20 -20 40 40' aria-hidden='true' fill='{}' stroke='currentColor' stroke-width='{}' stroke-linecap='round'><path d='{}'/></svg>",
            if d.open { "none" } else { "currentColor" },
            if d.open { 3 } else { 0 },
            p.to_svg()
        ));
        s = s.kid(&el("button", "tile").attr("type", "button").kid(&ic).kid(&span("", d.name)).click(move || {
            r.remove();
            app(|a| {
                let m = (a.scene().w.min(a.scene().h) * 0.4).round();
                let h = match d.id {
                    "line" => 1.,
                    "wave" => (m * 0.25).round(),
                    "arrow" | "bubble" => (m * 0.6).round(),
                    _ => m,
                };
                let wd = (m / 30.).max(2.);
                add_layer(a, d.name, Kind::Shape(Shape::new(d.id, m, h)), 3000., |l| {
                    let c = [1., 0.416, 0.239, 1.];
                    l.fill = Fill::solid(c);
                    if d.open {
                        l.strokes = vec![Stroke::new(wd, c)];
                    }
                });
                a.tab = "shape".into();
            })
        }));
    }
    let _ = b.kid(&g).kid(&panel_title("Figuras")).kid(&s);
}
fn panel_title(t: &str) -> El {
    el("h3", "sec").text(t)
}

// ------------------------------------------------------ explorador de efectos

const TW: u32 = 168;
const TH: u32 = 104;
thread_local! {
    static THUMBS: RefCell<HashMap<&'static str, Vec<u8>>> = RefCell::new(HashMap::new());
}

pub fn effects() {
    let (b, root) = sheet("Efectos", "side tall");
    let list = div("fxgrid");
    let search = el("input", "field").attr("type", "search").attr("placeholder", "Buscar efecto").attr("aria-label", "Buscar efecto");
    let mut cats = div("cats");
    let chips: Rc<RefCell<Vec<El>>> = Rc::default();
    let show = {
        let (list, root, chips) = (list.clone(), root.clone(), chips.clone());
        Rc::new(move |cat: &str, q: &str| {
            list.clear();
            for c in chips.borrow().iter() {
                c.class("on", q.is_empty() && c.0.get_attribute("data-cat").as_deref() == Some(cat));
            }
            let fold = |s: &str| {
                s.to_lowercase().chars().map(|c| match c {
                    'á' => 'a', 'é' => 'e', 'í' => 'i', 'ó' => 'o', 'ú' | 'ü' => 'u', c => c,
                }).collect::<String>()
            };
            let q = fold(q);
            let sel: Vec<&'static FxDef> = fx::all()
                .iter()
                .filter(|d| if q.is_empty() { d.cat == cat } else { fold(d.name).contains(&q) })
                .collect();
            let mut pend = vec![];
            for d in sel {
                let cv = el("canvas", "").attr("width", &TW.to_string()).attr("height", &TH.to_string());
                let root = root.clone();
                let card = el("button", "fxcard").attr("type", "button").kid(&cv).kid(&span("", d.name)).click(move || {
                    root.remove();
                    app(|a| {
                        if a.layer().is_none() {
                            return;
                        }
                        let id = a.edit(|p, _| p.new_id());
                        if let Some(e) = fx::create(id, d.id) {
                            a.edit_sel(|l| {
                                let mut e = e.clone();
                                e.id += l.id << 20;
                                l.effects.push(e)
                            });
                            a.tab = "fx".into();
                            a.dirty.panel = true;
                        }
                    })
                });
                let _ = list.clone().kid(&card);
                pend.push((d, cv));
            }
            spawn(fill_thumbs(pend));
        })
    };
    for (id, name) in fx::CATS {
        let s = show.clone();
        let sr = search.clone();
        let c = btn(name, "cat").attr("data-cat", id).click(move || {
            sr.input().set_value("");
            s(id, "")
        });
        chips.borrow_mut().push(c.clone());
        cats = cats.kid(&c);
    }
    let (s2, sr) = (show.clone(), search.clone());
    let search = search.on("input", move |_| s2("blur", &sr.input().value()));
    let _ = b.kid(&search).kid(&cats).kid(&list);
    show("blur", "");
}

/// Escena de muestra propia: cielo, sol, colinas y una ficha con letra.
fn sample(d: &'static FxDef) -> Project {
    let mut p = Project::new("", "", TW as f64, TH as f64, 30.);
    let mut add = |name: &str, kind: Kind, x: f64, y: f64, c: [f64; 4]| {
        let id = p.new_id();
        let mut l = Layer::new(id, name, kind, x, y, 0., 4000.);
        l.fill = Fill::solid(c);
        p.layers.insert(0, l);
        id
    };
    let edge = matches!(d.cat, "edge") || d.id == "matte_edge" || d.cat == "motion";
    if !edge {
        add("s", Kind::Shape(Shape::new("rect", 168., 104.)), 84., 52., [0.2, 0.25, 0.55, 1.]);
        add("o", Kind::Shape(Shape::new("ellipse", 40., 40.)), 118., 36., [1., 0.8, 0.35, 1.]);
        add("c", Kind::Shape(Shape::new("ellipse", 190., 90.)), 50., 104., [0.15, 0.55, 0.45, 1.]);
        add("d", Kind::Shape(Shape::new("ellipse", 150., 70.)), 140., 108., [0.9, 0.4, 0.3, 1.]);
    }
    let big = if edge { 62. } else { 40. };
    add("e", Kind::Shape(Shape::new("star", big, big)), if edge { 84. } else { 58. }, if edge { 54. } else { 46. }, [0.97, 0.96, 1., 1.]);
    if d.id == "chroma" {
        p.layers[4].fill = Fill::solid([0., 0.82, 0.19, 1.]);
    }
    if edge && !d.motion {
        let id = p.new_id();
        let mut l = Layer::new(id, "b", Kind::Shape(Shape::new("rect", 168., 104.)), 84., 52., 0., 4000.);
        l.fill = Fill::solid([0.36, 0.32, 0.5, 1.]);
        p.layers.push(l);
    }
    let top: Vec<Id> = if edge { vec![p.layers[0].id] } else { p.layers.iter().map(|l| l.id).collect() };
    let target = if edge { top[0] } else { edit::group(&mut p, &[], &top, false).unwrap_or(0) };
    let eid = p.new_id();
    if let (Some(mut e), Some(l)) = (fx::create(eid, d.id), edit::find_mut(&mut p.layers, target)) {
        // La muestra es pequeña: reduce distancias en píxeles.
        for q in &d.params {
            if q.max > 90. && !q.name.contains('%') && matches!(q.kind, fx::PKind::Float) && !matches!(q.id, "amt" | "prog" | "sat" | "con" | "thr" | "duty") && d.cat != "color" {
                if let Some(v) = e.params.get_mut(q.id) {
                    v.v[0] *= 0.3;
                }
            }
            if q.kind == fx::PKind::Point {
                if let Some(v) = e.params.get_mut(q.id) {
                    v.v[0] *= 0.3;
                    v.v[1] *= 0.3;
                }
            }
        }
        l.effects.push(e);
    }
    p
}

async fn fill_thumbs(list: Vec<(&'static FxDef, El)>) {
    for (d, cv) in list {
        if !cv.0.is_connected() {
            return;
        }
        let have = THUMBS.with(|t| t.borrow().get(d.id).cloned());
        let px = match have {
            Some(p) => p,
            None => {
                // El motor puede estar ocupado con otra miniatura o reproduciendo.
                let mut got = None;
                while got.is_none() && cv.0.is_connected() {
                    got = app(|a| if a.playing { None } else { a.gfx.take() });
                    if got.is_none() {
                        sleep(30).await;
                    }
                }
                let Some(mut g) = got else { return };
                let p = sample(d);
                let s = Scene { layers: &p.layers, w: p.w, h: p.h };
                // Motor aparte en caché: los ids de muestra no deben mezclarse con el proyecto.
                let t = if d.motion { 180. } else { 900. };
                let tex = app(|a| {
                    g.r.clear_cache();
                    g.r.render(&p, &s, t, Some([0.16, 0.14, 0.22, 1.]), Quality { density: 1., blur_samples: 8 }, &mut a.bank)
                });
                g.r.clear_cache();
                let r = g.read(&tex).await;
                app(|a| {
                    a.gfx = Some(g);
                    a.dirty.preview = true;
                });
                let Ok(p) = r else { continue };
                THUMBS.with(|t| t.borrow_mut().insert(d.id, p.clone()));
                p
            }
        };
        let c: &HtmlCanvasElement = cv.0.unchecked_ref();
        if let (Ok(Some(x)), Ok(i)) = (c.get_context("2d"), ImageData::new_with_u8_clamped_array(wasm_bindgen::Clamped(&px), TW)) {
            let _ = x.unchecked_into::<CanvasRenderingContext2d>().put_image_data(&i, 0, 0);
        }
    }
}
