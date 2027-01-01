//! Panel contextual: pestañas según el tipo de capa o ajustes del proyecto.

use crate::dom::*;
use crate::state::*;
use crate::ui::color::{color_row, swatch};
use crate::ui::widgets::*;
use crate::ui::{browse, home, prompt};
use crate::{fonts, stage};
use std::rc::Rc;
use vaiven_core::fx::PKind;
use vaiven_core::*;
use wasm_bindgen::JsCast;

fn tabs(l: &Layer) -> Vec<(&'static str, &'static str, &'static str)> {
    let mut v = vec![];
    match &l.kind {
        Kind::Audio { .. } => return vec![("sound", "sound", "Sonido"), ("time", "clock", "Tiempo")],
        Kind::Camera(_) => return vec![("move", "move", "Mover"), ("cam", "camera", "Cámara")],
        Kind::Null => return vec![("move", "move", "Mover"), ("fx", "fx", "Efectos")],
        Kind::Text(_) => v.push(("text", "text", "Texto")),
        Kind::Shape(_) | Kind::Path { .. } => {}
        Kind::Group(_) => {}
    }
    v.push(("move", "move", "Mover"));
    if !matches!(l.kind, Kind::Group(_)) {
        v.push(("fill", "fill", "Relleno"));
        v.push(("stroke", "stroke", "Borde"));
    }
    if matches!(l.kind, Kind::Shape(_) | Kind::Path { .. }) {
        v.push(("shape", "shape", "Forma"));
    }
    v.push(("fx", "fx", "Efectos"));
    v.push(("blend", "blend", "Mezcla"));
    v.push(("time", "clock", "Tiempo"));
    if l.media().is_some() {
        v.push(("sound", "sound", "Sonido"));
    }
    v
}

pub fn build(a: &mut App, d: &El) {
    let Some(l) = a.layer().cloned() else {
        let _ = d.clone().kid(&project(a));
        return;
    };
    let ts = tabs(&l);
    if !ts.iter().any(|t| t.0 == a.tab) {
        a.tab = ts[0].0.into();
    }
    let mut bar = div("tabs").attr("role", "tablist");
    for (id, ic, name) in &ts {
        let id = *id;
        let b = el("button", "tab")
            .attr("type", "button")
            .attr("role", "tab")
            .attr("aria-selected", if a.tab == id { "true" } else { "false" })
            .kid(&icon(ic))
            .kid(&span("", name))
            .click(move || {
                app(|a| {
                    a.tab = id.into();
                    a.focus = None;
                    a.dirty.panel = true;
                    a.dirty.sync = true;
                })
            });
        b.class("on", a.tab == id);
        bar = bar.kid(&b);
    }
    let body = div("pane");
    let body = match a.tab.as_str() {
        "move" => transform(a, body),
        "fill" => fill(a, &l, body),
        "stroke" => stroke(a, &l, body),
        "shape" => shape(a, &l, body),
        "text" => text(a, &l, body),
        "fx" => effects(a, &l, body),
        "blend" => blend(a, &l, body),
        "time" => time(a, &l, body),
        "sound" => sound(a, body),
        "cam" => body
            .kid(&prop_row(a, "cam.fov", "Campo de visión", &[n(0, "Ángulo", 1., 170., 0.25, "°")]))
            .kid(&prop_row(a, "cam.focus", "Distancia de enfoque", &[n(0, "Plano Z", -20000., 20000., 2., "")]))
            .kid(&prop_row(a, "cam.blur", "Desenfoque por distancia", &[n(0, "Intensidad", 0., 400., 1., "").bar()])),
        _ => body,
    };
    let name = l.name.clone();
    let head = div("dock-head")
        .kid(&btn(&l.name, "lname").attr("title", "Cambiar nombre").click(move || {
            prompt("Nombre de la capa", &name, |v| app(|a| a.edit_layer(|l| l.name = v)))
        }))
        .kid(&tags(&l))
        .kid(&ibtn("check", "Cerrar panel", "ghost").click(|| app(|a| a.select(None, false))));
    let _ = d.clone().kids(&[head, bar, body]);
}

fn tags(l: &Layer) -> El {
    let mut g = div("tags");
    for (i, c) in ["#7a7590", "#ff6a3d", "#ffc247", "#6fd08c", "#4fb7e8", "#8f8bff", "#e07bd0"].iter().enumerate() {
        let b = el("button", "tag")
            .attr("type", "button")
            .attr("aria-label", &format!("Etiqueta de color {i}"))
            .css("background", c)
            .click(move || app(|a| a.edit_sel(|l| l.tag = i as u8)));
        b.class("on", l.tag as usize == i);
        g = g.kid(&b);
    }
    g
}

fn transform(a: &mut App, b: El) -> El {
    let (w, h) = (a.scene().w, a.scene().h);
    let b = b
        .kid(&prop_row(a, "tf.pos", "Posición", &[
            n(0, "X", -50000., 50000., 1., ""),
            n(1, "Y", -50000., 50000., 1., ""),
            n(2, "Z", -50000., 50000., 1., ""),
        ]))
        .kid(&uniform_scale(a))
        .kid(&prop_row(a, "tf.rot", "Rotación", &[
            n(2, "Z", -36000., 36000., 0.5, "°"),
            n(0, "X", -36000., 36000., 0.5, "°"),
            n(1, "Y", -36000., 36000., 0.5, "°"),
        ]))
        .kid(&prop_row(a, "tf.skew", "Inclinar", &[n(0, "X", -89., 89., 0.25, "°"), n(1, "Y", -89., 89., 0.25, "°")]))
        .kid(&prop_row(a, "tf.pivot", "Pivote", &[n(0, "X", -20000., 20000., 1., ""), n(1, "Y", -20000., 20000., 1., "")]))
        .kid(&prop_row(a, "tf.opacity", "Opacidad", &[n(0, "Nivel", 0., 100., 1., "%").k(100.).bar()]));
    let go = |l: &str, x: Option<f64>, y: Option<f64>| {
        btn(l, "btn").click(move || {
            app(|a| {
                let Some(l) = a.layer().cloned() else { return };
                let t = a.lt();
                let s = a.bank.ras.measure(&l, t);
                let k = l.tf.scale.at(t);
                let half = [s[0] * k[0].abs() / 2., s[1] * k[1].abs() / 2.];
                a.set_prop("tf.pos", |p| {
                    // -1, 0, 1 = borde inicial, centro, borde final
                    if let Some(x) = x {
                        p[0] = (x + 1.) / 2. * w - x * half[0];
                    }
                    if let Some(y) = y {
                        p[1] = (y + 1.) / 2. * h - y * half[1];
                    }
                });
                a.commit();
            })
        })
    };
    let fit = |l: &str, cover: bool| {
        btn(l, "btn").click(move || {
            app(|a| {
                let Some(l) = a.layer().cloned() else { return };
                let s = a.bank.ras.measure(&l, a.lt());
                let (x, y) = (w / s[0].max(1.), h / s[1].max(1.));
                let k = if cover { x.max(y) } else { x.min(y) };
                a.set_prop("tf.scale", |p| {
                    p[0] = k;
                    p[1] = k;
                });
                a.set_prop("tf.pos", |p| {
                    p[0] = w / 2.;
                    p[1] = h / 2.;
                });
                a.commit();
            })
        })
    };
    let parents: Vec<(Id, String)> = {
        let s = a.scene();
        let me = a.primary().unwrap_or(0);
        s.layers
            .iter()
            .filter(|l| l.id != me && !matches!(l.kind, Kind::Audio { .. } | Kind::Camera(_)) && edit::can_parent(s.layers, me, l.id))
            .map(|l| (l.id, l.name.clone()))
            .collect()
    };
    let cur = a.layer().and_then(|l| l.parent);
    let names: Vec<String> = std::iter::once("Ninguna".to_string()).chain(parents.iter().map(|p| p.1.clone())).collect();
    let idx = parents.iter().position(|p| Some(p.0) == cur).map_or(0, |i| i + 1);
    b.kid(&section("Alinear"))
        .kid(&div("chips").kids(&[
            go("Izquierda", Some(-1.), None),
            go("Centro", Some(0.), Some(0.)),
            go("Derecha", Some(1.), None),
            go("Arriba", None, Some(-1.)),
            go("Abajo", None, Some(1.)),
            fit("Encajar", false),
            fit("Llenar", true),
            btn("Reflejar ↔", "btn").click(|| app(|a| {
                a.set_prop("tf.scale", |p| p[0] = -p[0]);
                a.commit()
            })),
            btn("Reflejar ↕", "btn").click(|| app(|a| {
                a.set_prop("tf.scale", |p| p[1] = -p[1]);
                a.commit()
            })),
            btn("Centrar pivote", "btn").click(|| app(|a| {
                let Some(l) = a.layer().cloned() else { return };
                let t = a.lt();
                stage::set_pivot(a, &l, t, [0., 0.]);
                a.commit();
            })),
        ]))
        .kid(&section("Vínculo"))
        .kid(&select("Seguir a", &names, idx, move |i| {
            let p = if i == 0 { None } else { parents.get(i - 1).map(|p| p.0) };
            app(|a| set_parent(a, p));
        }))
}

/// Vincula conservando la posición visual en el instante actual.
fn set_parent(a: &mut App, p: Option<Id>) {
    let Some(l) = a.layer().cloned() else { return };
    let t = a.local();
    let m = {
        let s = a.scene();
        let old = s.world(&l, t);
        let pw = p.and_then(|i| edit::find(s.layers, i)).map(|q| s.world(q, t)).unwrap_or_default();
        pw.inverse().unwrap_or_default().mul(&old)
    };
    let lt = t - l.start;
    a.edit_layer(|l| {
        l.parent = p;
        if l.tf.pos.animated() || l.tf.rot.animated() || l.tf.scale.animated() {
            // Con animación se conserva la trayectoria relativa.
            return;
        }
        let pv = l.tf.pivot.at(lt);
        let q = m.apply(pv[0], pv[1], 0., 1.);
        l.tf.pos.v = [q[0], q[1], q[2], 0.];
        let sx = m.0[0].hypot(m.0[1]);
        let sy = m.0[4].hypot(m.0[5]);
        if l.tf.rot.v[0] == 0. && l.tf.rot.v[1] == 0. {
            l.tf.rot.v[2] = m.0[1].atan2(m.0[0]).to_degrees();
            l.tf.scale.v[0] = sx;
            l.tf.scale.v[1] = sy * l.tf.scale.v[1].signum();
        }
    });
}

fn uniform_scale(a: &mut App) -> El {
    let r = prop_row(a, "tf.scale", "Escala", &[n(0, "X", -10000., 10000., 0.5, "%").k(100.), n(1, "Y", -10000., 10000., 0.5, "%").k(100.)]);
    let s = scrub(
        a,
        n(0, "Ambas", -10000., 10000., 0.5, "%").k(100.),
        Rc::new(|a| a.layer().map(|l| l.tf.scale.at(a.lt())[0])),
        Rc::new(|a, v| {
            a.set_prop("tf.scale", |p| {
                let k = if p[0].abs() > 1e-4 { p[1] / p[0] } else { 1. };
                p[0] = v;
                p[1] = v * k;
            })
        }),
    );
    if let Ok(Some(g)) = r.0.query_selector(".scrubs") {
        let _ = g.insert_before(&s.0, g.first_child().as_ref());
    }
    r
}

fn media_list(a: &App) -> Vec<(Id, String)> {
    a.doc.media.iter().filter(|m| m.kind != MediaKind::Audio).map(|m| (m.id, m.name.clone())).collect()
}

fn fill(a: &mut App, l: &Layer, b: El) -> El {
    let f = &l.fill;
    let kinds = [
        (FillKind::Solid, "Color"),
        (FillKind::Linear, "Lineal"),
        (FillKind::Radial, "Radial"),
        (FillKind::Sweep, "Cónico"),
        (FillKind::Media, "Medio"),
        (FillKind::Backdrop, "Fondo"),
        (FillKind::None, "Nada"),
    ];
    let cur = kinds.iter().position(|k| k.0 == f.kind).unwrap_or(0);
    let names: Vec<(&str, &str)> = kinds.iter().map(|k| ("", k.1)).collect();
    let b = b.kid(&seg(&names, cur, move |i| {
        app(|a| {
            let first = media_list(a).first().map(|m| m.0);
            if kinds[i].0 == FillKind::Media && first.is_none() {
                super::toast("Importa antes una imagen o un video con el botón +");
                return;
            }
            a.edit_layer(|l| {
                l.fill.kind = kinds[i].0;
                if l.fill.kind == FillKind::Media && l.fill.media.is_none() {
                    l.fill.media = first;
                }
            })
        })
    }));
    match f.kind {
        FillKind::Solid => b.kid(&color_row(a, "fill.color", "Color")),
        FillKind::Linear | FillKind::Radial | FillKind::Sweep => {
            let mut b = b;
            for (i, s) in f.stops.iter().enumerate() {
                let row = color_row(a, &format!("fill.stop.{i}"), &format!("Parada {}", i + 1));
                let pos = scrub(
                    a,
                    n(0, "Lugar", 0., 100., 1., "%").k(100.).bar(),
                    Rc::new(move |a| a.layer()?.fill.stops.get(i).map(|s| s.at)),
                    Rc::new(move |a, v| live_layer(a, |l| {
                        if let Some(s) = l.fill.stops.get_mut(i) {
                            s.at = v;
                        }
                    })),
                );
                let _ = s;
                let many = f.stops.len() > 2;
                let row = row.kid(&pos);
                let row = if many {
                    row.kid(&ibtn("close", "Quitar parada", "ghost sm").click(move || app(|a| a.edit_layer(|l| {
                        if l.fill.stops.len() > 2 {
                            l.fill.stops.remove(i);
                        }
                    }))))
                } else {
                    row
                };
                b = b.kid(&row);
            }
            b.kid(&div("chips").kids(&[
                btn("Añadir parada", "btn").click(|| app(|a| a.edit_layer(|l| {
                    let s = &mut l.fill.stops;
                    if s.len() < 8 {
                        let (p, q) = (s[s.len() - 2].clone(), s[s.len() - 1].clone());
                        let mut m = [0.; 4];
                        for (i, v) in m.iter_mut().enumerate() {
                            *v = (p.color.v[i] + q.color.v[i]) / 2.;
                        }
                        let at = s.len() - 1;
                        s.insert(at, Stop { at: (p.at + q.at) / 2., color: Prop::new(&m) });
                    }
                }))),
                btn("Invertir", "btn").click(|| app(|a| a.edit_layer(|l| {
                    l.fill.stops.iter_mut().for_each(|s| s.at = 1. - s.at);
                    l.fill.stops.reverse();
                }))),
            ]))
            .kid(&prop_row(a, "fill.g0", "Inicio del degradado", &[n(0, "X", -500., 500., 0.5, "%").k(100.), n(1, "Y", -500., 500., 0.5, "%").k(100.)]))
            .kid(&prop_row(a, "fill.g1", "Fin del degradado", &[n(0, "X", -500., 500., 0.5, "%").k(100.), n(1, "Y", -500., 500., 0.5, "%").k(100.)]))
        }
        FillKind::Media => {
            let ms = media_list(a);
            let names: Vec<String> = ms.iter().map(|m| m.1.clone()).collect();
            let i = ms.iter().position(|m| Some(m.0) == f.media).unwrap_or(0);
            b.kid(&select("Archivo", &names, i, move |i| {
                let id = ms[i].0;
                app(|a| a.edit_layer(|l| l.fill.media = Some(id)))
            }))
            .kid(&seg(&[("", "Cubrir"), ("", "Contener"), ("", "Estirar")], f.fit as usize, |i| {
                app(|a| a.edit_layer(|l| l.fill.fit = [Fit::Cover, Fit::Contain, Fit::Stretch][i]))
            }))
            .kid(&prop_row(a, "fill.frame", "Encuadre dentro de la forma", &[
                n(0, "X", -20000., 20000., 1., ""),
                n(1, "Y", -20000., 20000., 1., ""),
                n(2, "Zoom", 1., 5000., 0.5, "%").k(100.),
                n(3, "Giro", -3600., 3600., 0.5, "°"),
            ]))
        }
        FillKind::Backdrop => b.kid(&el("p", "muted").text("La forma muestra lo que hay debajo. Añádele efectos para usarla como capa de ajuste, lente o cristal.")),
        FillKind::None => b,
    }
}

fn live_layer(a: &mut App, f: impl FnOnce(&mut Layer)) {
    let Some(id) = a.primary() else { return };
    a.live(|p, path| {
        if let Some(l) = edit::find_mut(edit::layers_mut(p, path), id) {
            f(l)
        }
    });
}

fn add_effect(kind: &'static str) -> impl FnMut() {
    move || {
        app(|a| {
            let id = a.edit(|p, _| p.new_id());
            if let Some(e) = fx::create(id, kind) {
                a.edit_layer(|l| l.effects.push(e));
                a.tab = "fx".into();
            }
        })
    }
}

fn stroke(a: &mut App, l: &Layer, mut b: El) -> El {
    for (i, s) in l.strokes.iter().enumerate() {
        let row = color_row(a, &format!("stroke.{i}.color"), &format!("Borde {}", i + 1));
        let row = row
            .kid(&ibtn(if s.on { "eye" } else { "eye_off" }, "Mostrar u ocultar borde", "ghost sm").click(move || app(|a| a.edit_layer(|l| l.strokes[i].on = !l.strokes[i].on))))
            .kid(&ibtn("trash", "Quitar borde", "ghost sm").click(move || app(|a| a.edit_layer(|l| {
                l.strokes.remove(i);
            }))));
        b = b
            .kid(&row)
            .kid(&prop_row(a, &format!("stroke.{i}.width"), "Grosor", &[n(0, "Grosor", 0., 2000., 0.5, "")]))
            .kid(&prop_row(a, &format!("stroke.{i}.dash"), "Guiones", &[n(0, "Guion", 0., 4000., 1., ""), n(1, "Hueco", 0., 4000., 1., ""), n(2, "Desfase", -40000., 40000., 1., "")]))
            .kid(&seg(&[("", "Centro"), ("", "Dentro"), ("", "Fuera")], s.align as usize, move |k| {
                app(|a| a.edit_layer(|l| l.strokes[i].align = [StrokeAlign::Center, StrokeAlign::Inside, StrokeAlign::Outside][k]))
            }))
            .kid(&seg(&[("", "Redondo"), ("", "Recto"), ("", "Cuadrado")], s.cap as usize, move |k| {
                app(|a| a.edit_layer(|l| l.strokes[i].cap = [Cap::Round, Cap::Butt, Cap::Square][k]))
            }));
    }
    let w = (a.scene().w / 120.).round().max(2.);
    b.kid(&div("chips").kids(&[
        btn("Añadir borde", "btn").click(move || app(|a| a.edit_layer(|l| l.strokes.push(Stroke::new(w, [1.; 4]))))),
        btn("Añadir sombra", "btn").click(add_effect("shadow")),
        btn("Contorno por silueta", "btn").click(add_effect("outline")),
        btn("Neón", "btn").click(add_effect("neon")),
    ]))
}

fn shape(a: &mut App, l: &Layer, b: El) -> El {
    let b = match &l.kind {
        Kind::Shape(s) => {
            let names: Vec<String> = shapes::SHAPES.iter().map(|s| s.name.to_string()).collect();
            let i = shapes::SHAPES.iter().position(|d| d.id == s.kind).unwrap_or(0);
            let mut b = b
                .kid(&select("Figura", &names, i, |i| {
                    app(|a| a.edit_layer(|l| {
                        if let Kind::Shape(s) = &mut l.kind {
                            let d = &shapes::SHAPES[i];
                            let mut q = Shape::new(d.id, 10., 10.);
                            q.size = s.size.clone();
                            for (k, p) in &mut q.params {
                                if let Some(o) = s.params.get(k) {
                                    *p = o.clone();
                                }
                            }
                            *s = q;
                            if d.open && l.strokes.is_empty() {
                                l.strokes.push(Stroke::new(8., l.fill.color.v));
                            }
                        }
                    }))
                }))
                .kid(&prop_row(a, "shape.size", "Tamaño", &[n(0, "Ancho", 0., 20000., 1., ""), n(1, "Alto", 0., 20000., 1., "")]));
            if let Some(d) = shapes::def(&s.kind) {
                for p in d.params {
                    let st = if p.max - p.min > 50. { 1. } else { 0.1 };
                    b = b.kid(&prop_row(a, &format!("shape.{}", p.id), p.name, &[n(0, p.name, p.min, p.max, st, "").bar()]));
                }
            }
            b.kid(&div("chips").kid(&btn("Convertir en trazado editable", "btn").click(|| {
                app(|a| {
                    let t = a.lt();
                    a.edit_layer(|l| {
                        if let Some(p) = l.path(t) {
                            l.kind = Kind::Path { contours: p.to_contours(), even_odd: false };
                        }
                    });
                    stage::set_tool(a, Tool::Nodes);
                })
            })))
        }
        Kind::Path { contours, even_odd } => {
            let n: usize = contours.iter().map(|c| c.nodes.len()).sum();
            let closed = contours.iter().all(|c| c.closed);
            b.kid(&el("p", "muted").text(&format!("{} contorno(s), {n} nodos", contours.len())))
                .kid(&div("chips").kids(&[
                    btn(if a.tool == Tool::Nodes { "Terminar edición" } else { "Editar nodos" }, "btn").click(|| {
                        app(|a| stage::set_tool(a, if a.tool == Tool::Nodes { Tool::Select } else { Tool::Nodes }))
                    }),
                    btn("Añadir nodo", "btn").click(|| app(stage::add_node)),
                    btn("Quitar último nodo", "btn").click(|| app(|a| a.edit_layer(|l| {
                        if let Kind::Path { contours, .. } = &mut l.kind {
                            if let Some(c) = contours.last_mut() {
                                if c.nodes.len() > 2 {
                                    c.nodes.pop();
                                } else if contours.len() > 1 {
                                    contours.pop();
                                }
                            }
                        }
                    }))),
                    btn("Suavizar", "btn").click(|| app(|a| a.edit_layer(|l| {
                        if let Kind::Path { contours, .. } = &mut l.kind {
                            for c in contours {
                                let pts: Vec<_> = c.nodes.iter().map(|n| n.p).collect();
                                let m = pts.len();
                                for (i, nd) in c.nodes.iter_mut().enumerate() {
                                    if !c.closed && (i == 0 || i + 1 == m) {
                                        continue;
                                    }
                                    let (p, q) = (pts[(i + m - 1) % m], pts[(i + 1) % m]);
                                    let d = [(q[0] - p[0]) / 6., (q[1] - p[1]) / 6.];
                                    (nd.i, nd.o) = ([-d[0], -d[1]], d);
                                }
                            }
                        }
                    }))),
                ]))
                .kid(&toggle("Cerrar contornos", closed, |v| app(|a| a.edit_layer(|l| {
                    if let Kind::Path { contours, .. } = &mut l.kind {
                        contours.iter_mut().for_each(|c| c.closed = v);
                    }
                }))))
                .kid(&toggle("Huecos por superposición", *even_odd, |v| app(|a| a.edit_layer(|l| {
                    if let Kind::Path { even_odd, .. } = &mut l.kind {
                        *even_odd = v;
                    }
                }))))
        }
        _ => b,
    };
    b.kid(&section("Dibujar trazo"))
        .kid(&prop_row(a, "trim", "Recorte del borde", &[
            n(0, "Inicio", 0., 100., 0.5, "%").bar(),
            n(1, "Fin", 0., 100., 0.5, "%").bar(),
            n(2, "Desfase", -1000., 1000., 0.5, "%"),
        ]))
        .kid(&btn("Animar como si se dibujara", "btn wide").click(|| {
            app(|a| a.edit_layer(|l| {
                let d = l.dur().min(1500.);
                l.trim.keys = vec![
                    Key { t: 0., v: [0., 0., 0., 0.], e: Ease::SMOOTH },
                    Key { t: d, v: [0., 100., 0., 0.], e: Ease::Linear },
                ];
                if l.strokes.is_empty() {
                    l.strokes.push(Stroke::new(8., [1.; 4]));
                }
            }))
        }))
}

fn edit_text(a: &mut App, f: impl FnOnce(&mut Text)) {
    a.edit_layer(|l| {
        if let Kind::Text(t) = &mut l.kind {
            f(t)
        }
    })
}

fn text(a: &mut App, l: &Layer, b: El) -> El {
    let Kind::Text(t) = &l.kind else { return b };
    let ta = el("textarea", "field text").attr("rows", "3").attr("aria-label", "Texto").attr("placeholder", "Escribe aquí");
    ta.0.unchecked_ref::<web_sys::HtmlTextAreaElement>().set_value(&t.text);
    let t2 = ta.clone();
    let ta = ta
        .on("input", move |_| {
            let v = t2.0.unchecked_ref::<web_sys::HtmlTextAreaElement>().value();
            app(|a| live_layer(a, |l| {
                if let Kind::Text(t) = &mut l.kind {
                    t.text = v;
                }
            }));
        })
        .on("keydown", |e| e.stop_propagation())
        .on("blur", |_| app(|a| a.commit()));
    let mut names: Vec<String> = fonts::FAMILIES.iter().map(|f| f.name.to_string()).collect();
    names.extend(fonts::custom().into_iter().map(|f| f.0));
    if !names.contains(&t.font) {
        names.push(t.font.clone());
    }
    let i = names.iter().position(|f| *f == t.font).unwrap_or(0);
    let weights = [100u16, 200, 300, 400, 500, 600, 700, 800, 900];
    let wl: Vec<String> = ["Fina", "Extraligera", "Ligera", "Normal", "Media", "Seminegrita", "Negrita", "Extranegrita", "Negra"].map(String::from).to_vec();
    let wi = weights.iter().position(|w| *w == t.weight).unwrap_or(3);
    let an = &t.anim;
    let ns = names.clone();
    let b = b
        .kid(&ta)
        .kid(&select("Tipografía", &names, i, move |i| {
            let f = ns[i].clone();
            use_font(f.clone());
            app(|a| edit_text(a, |t| t.font = f));
        }))
        .kid(&btn("Importar tipografía (TTF, OTF, WOFF)", "btn wide").click(|| {
            super::pick_files(".ttf,.otf,.woff,.woff2", false, |v| {
                if let Some(f) = v.into_iter().next() {
                    spawn(super::import_font(f));
                }
            })
        }))
        .kid(&select("Grosor", &wl, wi, move |i| app(|a| edit_text(a, |t| t.weight = weights[i]))))
        .kid(&seg(&[("", "Izquierda"), ("", "Centro"), ("", "Derecha")], t.align as usize, |i| {
            app(|a| edit_text(a, |t| t.align = [Align::Left, Align::Center, Align::Right][i]))
        }))
        .kid(&toggle("Cursiva", t.italic, |v| app(|a| edit_text(a, |t| t.italic = v))))
        .kid(&prop_row(a, "text.size", "Tamaño", &[n(0, "Cuerpo", 1., 4000., 1., "")]))
        .kid(&prop_row(a, "text.spacing", "Espacio entre letras", &[n(0, "Espacio", -500., 3000., 1., "")]))
        .kid(&prop_row(a, "text.leading", "Interlineado", &[n(0, "Altura", 30., 400., 1., "%")]))
        .kid(&prop_row(a, "text.wrap", "Ancho de caja (0 = libre)", &[n(0, "Ancho", 0., 20000., 2., "")]))
        .kid(&prop_row(a, "text.curve", "Curvar", &[n(0, "Arco", -360., 360., 1., "°")]))
        .kid(&section("Animador de texto"))
        .kid(&toggle("Activar animador", an.on, |v| app(|a| edit_text(a, |t| t.anim.on = v))));
    if !an.on {
        return b;
    }
    b.kid(&seg(&[("", "Letras"), ("", "Palabras"), ("", "Líneas")], an.unit as usize, |i| {
        app(|a| edit_text(a, |t| t.anim.unit = [Unit::Char, Unit::Word, Unit::Line][i]))
    }))
    .kid(&seg(&[("", "Orden"), ("", "Inverso"), ("", "Centro"), ("", "Azar")], an.order as usize, |i| {
        app(|a| edit_text(a, |t| t.anim.order = [Order::Forward, Order::Backward, Order::Center, Order::Random][i]))
    }))
    .kid(&prop_row(a, "ta.progress", "Progreso", &[n(0, "Progreso", 0., 100., 0.5, "%").bar()]))
    .kid(&div("chips").kids(&[
        btn("Animar entrada", "btn").click(|| app(|a| edit_keys(a, 0., 100., false))),
        btn("Animar salida", "btn").click(|| app(|a| edit_keys(a, 100., 0., true))),
    ]))
    .kid(&prop_row(a, "ta.overlap", "Solapamiento", &[n(0, "Solape", 0., 100., 1., "%").bar()]))
    .kid(&prop_row(a, "ta.offset", "Desplazamiento inicial", &[n(0, "X", -5000., 5000., 1., ""), n(1, "Y", -5000., 5000., 1., "")]))
    .kid(&prop_row(a, "ta.rot", "Rotación inicial", &[n(0, "Giro", -1080., 1080., 1., "°")]))
    .kid(&prop_row(a, "ta.scale", "Escala inicial", &[n(0, "Escala", 0., 1000., 1., "%")]))
    .kid(&prop_row(a, "ta.alpha", "Opacidad inicial", &[n(0, "Nivel", 0., 100., 1., "%").bar()]))
}
fn edit_keys(a: &mut App, from: f64, to: f64, end: bool) {
    a.edit_layer(|l| {
        let d = l.dur();
        let len = (d * 0.4).min(1200.);
        if let Kind::Text(t) = &mut l.kind {
            let s = if end { d - len } else { 0. };
            let p = &mut t.anim.progress;
            p.keys.retain(|k| k.t < s - 1. || k.t > s + len + 1.);
            for (t, v) in [(s, from), (s + len, to)] {
                let i = p.keys.partition_point(|k| k.t < t);
                p.keys.insert(i, Key { t, v: [v, 0., 0., 0.], e: Ease::Linear });
            }
        }
    });
}

fn effects(a: &mut App, l: &Layer, b: El) -> El {
    let mut b = b.kid(&el("button", "btn main wide").attr("type", "button").kid(&icon("add")).kid(&span("", "Añadir efecto")).click(browse::effects));
    let n_fx = l.effects.len();
    for (i, e) in l.effects.iter().enumerate() {
        let id = e.id;
        let d = fx::get(&e.kind);
        let name = d.map_or(e.kind.trim_start_matches('?'), |d| d.name);
        let open = a.focus.as_deref() != Some(&format!("-fx{id}"));
        let head = div("fx-head")
            .kid(&btn(name, "fx-name").attr("aria-expanded", if open { "true" } else { "false" }).click(move || {
                app(|a| {
                    let k = format!("-fx{id}");
                    a.focus = if a.focus.as_deref() == Some(&k) { None } else { Some(k) };
                    a.dirty.panel = true;
                })
            }))
            .kid(&ibtn("up", "Subir efecto", "ghost sm").click(move || app(|a| a.edit_layer(|l| {
                if i > 0 {
                    l.effects.swap(i, i - 1)
                }
            }))))
            .kid(&ibtn("down", "Bajar efecto", "ghost sm").click(move || app(|a| a.edit_layer(|l| {
                if i + 1 < n_fx {
                    l.effects.swap(i, i + 1)
                }
            }))))
            .kid(&ibtn("copy", "Duplicar efecto", "ghost sm").click(move || app(|a| {
                let nid = a.edit(|p, _| p.new_id());
                a.edit_layer(|l| {
                    let c = Effect { id: nid, ..l.effects[i].clone() };
                    l.effects.insert(i + 1, c);
                })
            })))
            .kid(&ibtn(if e.on { "eye" } else { "eye_off" }, "Activar o desactivar efecto", "ghost sm").click(move || app(|a| a.edit_layer(|l| l.effects[i].on = !l.effects[i].on))))
            .kid(&ibtn("trash", "Quitar efecto", "ghost sm").click(move || app(|a| a.edit_layer(|l| {
                l.effects.remove(i);
            }))));
        let mut card = div("fx").kid(&head);
        card.class("off", !e.on);
        match d {
            Some(d) if open => {
                for p in &d.params {
                    let path = format!("fx.{id}.{}", p.id);
                    card = card.kid(&match p.kind {
                        PKind::Float => {
                            let st = if p.max - p.min > 400. { 1. } else if p.max - p.min > 40. { 0.5 } else { 0.05 };
                            prop_row(a, &path, p.name, &[n(0, p.name, p.min, p.max, st, "").bar()])
                        }
                        PKind::Angle => prop_row(a, &path, p.name, &[n(0, p.name, p.min, p.max, 1., "°")]),
                        PKind::Point => prop_row(a, &path, p.name, &[n(0, "X", -20000., 20000., 1., ""), n(1, "Y", -20000., 20000., 1., "")]),
                        PKind::Color => color_row(a, &path, p.name),
                        PKind::Bool => {
                            let on = e.params.get(p.id).is_some_and(|v| v.v[0] > 0.5);
                            toggle(p.name, on, move |v| app(|a| {
                                a.set_prop(&path, |x| x[0] = v as i32 as f64);
                                a.commit();
                            }))
                        }
                        PKind::Enum => {
                            let o: Vec<String> = p.options.iter().map(|s| s.to_string()).collect();
                            let c = e.params.get(p.id).map_or(0., |v| v.v[0]).max(0.) as usize;
                            select(p.name, &o, c, move |i| app(|a| {
                                a.set_prop(&path, |x| x[0] = i as f64);
                                a.commit();
                            }))
                        }
                    });
                }
            }
            None => card = card.kid(&el("p", "muted").text("Efecto de otro editor sin equivalente. Se conserva intacto y se volverá a escribir al exportar XML.")),
            _ => {}
        }
        b = b.kid(&card);
    }
    if l.effects.is_empty() {
        b = b.kid(&el("p", "muted").text("Los efectos se aplican de arriba abajo. Puedes animar cualquiera de sus parámetros con fotogramas clave."));
    }
    b
}

fn blend(a: &mut App, l: &Layer, b: El) -> El {
    let b = b.kid(&prop_row(a, "tf.opacity", "Opacidad", &[n(0, "Nivel", 0., 100., 1., "%").k(100.).bar()]));
    let mut g = div("grid-opts");
    for (m, name) in Blend::ALL {
        let o = btn(name, "opt").click(move || app(|a| a.edit_sel(|l| l.blend = m)));
        o.class("on", l.blend == m);
        g = g.kid(&o);
    }
    b.kid(&section("Modo de fusión"))
        .kid(&g)
        .kid(&section("Recorte y movimiento"))
        .kid(&toggle("Recortar a la capa inferior", l.clip_below, |v| app(|a| a.edit_sel(|l| l.clip_below = v))))
        .kid(&scrub(
            a,
            n(0, "Desenfoque de movimiento", 0., 720., 5., "°").bar(),
            Rc::new(|a| a.layer().map(|l| l.shutter)),
            Rc::new(|a, v| live_layer(a, |l| l.shutter = v)),
        ))
        .kid(&el("p", "muted").text("180° equivale al obturador de una cámara de cine. Afecta a cualquier cambio de posición, escala o giro."))
}

fn time(a: &mut App, l: &Layer, b: El) -> El {
    let edge = |a: &mut App, name: &str, left: bool| {
        scrub(
            a,
            n(0, name, 0., 36000., 0.02, " s").k(0.001),
            Rc::new(move |a| a.layer().map(|l| if left { l.start } else { l.end })),
            Rc::new(move |a, v| {
                let Some(id) = a.primary() else { return };
                a.live(|p, path| {
                    if left {
                        let v = p.snap(v).max(0.);
                        if let Some(l) = edit::find_mut(edit::layers_mut(p, path), id) {
                            let d = v - l.start;
                            l.start += d;
                            l.end += d;
                        }
                    } else {
                        crate::timeline::trim(p, path, id, false, v)
                    }
                })
            }),
        )
    };
    let b = b.kid(&div("scrubs").kid(&edge(a, "Empieza", true)).kid(&edge(a, "Termina", false)));
    let Some(m) = l.media().and_then(|m| a.doc.media(m)).cloned() else { return b };
    if m.kind == MediaKind::Image {
        return b;
    }
    let md = m.dur;
    let b = b
        .kid(&section("Reproducción"))
        .kid(&scrub(
            a,
            n(0, "Velocidad", 5., 5000., 1., "%").k(100.),
            Rc::new(|a| a.layer().map(|l| l.clip.speed)),
            Rc::new(|a, v| {
                let Some(id) = a.primary() else { return };
                // Siempre desde el original del gesto: evita acumular redondeos.
                a.live_from_base(|p, path| {
                    if let Some(l) = edit::find_mut(edit::layers_mut(p, path), id) {
                        edit::set_speed(l, v)
                    }
                })
            }),
        ))
        .kid(&scrub(
            a,
            n(0, "Entrada del medio", 0., md / 1000., 0.02, " s").k(0.001),
            Rc::new(|a| a.layer().map(|l| l.clip.start)),
            Rc::new(|a, v| live_layer(a, |l| l.clip.start = v)),
        ))
        .kid(&toggle("Invertir", l.clip.reverse, |v| app(|a| a.edit_layer(|l| l.clip.reverse = v))))
        .kid(&toggle("Repetir en bucle", l.clip.looped, |v| app(|a| a.edit_layer(|l| l.clip.looped = v))));
    if m.kind == MediaKind::Audio {
        return b;
    }
    let on = l.clip.remap.animated();
    let b = b.kid(&section("Remapeo de tiempo")).kid(&toggle("Controlar con fotogramas clave", on, move |v| {
        app(|a| a.edit_layer(|l| {
            let d = l.dur();
            let c = l.clip.clone();
            l.clip.remap = Prop::one(0.);
            if v {
                let k = |t: f64| Key { t, v: [c.media_time(t, d, md), 0., 0., 0.], e: Ease::Linear };
                l.clip.remap.keys = vec![k(0.), k(d)];
            }
        }))
    }));
    let b = if on {
        b.kid(&prop_row(a, "clip.remap", "Instante del video", &[n(0, "Instante", 0., md / 1000., 0.02, " s").k(0.001).bar()]))
            .kid(&el("p", "muted").text("El sonido de la capa se silencia mientras el remapeo está activo."))
    } else {
        b
    };
    b.kid(&div("chips").kids(&[
        btn("Congelar aquí", "btn").click(move || app(|a| {
            let t = a.lt();
            a.edit_layer(|l| {
                let v = l.clip.media_time(t, l.dur(), md);
                l.clip.remap = Prop::one(v);
                l.clip.remap.keys = vec![Key { t: 0., v: [v, 0., 0., 0.], e: Ease::Hold }];
            })
        })),
        btn("Extraer audio", "btn").click(|| app(|a| {
            let Some(src) = a.layer().cloned() else { return };
            let Some(m) = src.media() else { return };
            a.edit(|p, path| {
                let id = p.new_id();
                let mut n = Layer::new(id, &format!("{} (audio)", src.name), Kind::Audio { media: m }, 0., 0., src.start, src.end);
                n.clip = src.clip.clone();
                let v = edit::layers_mut(p, path);
                if let Some(i) = v.iter().position(|l| l.id == src.id) {
                    v[i].clip.mute = true;
                    v.insert(i + 1, n);
                }
            });
        })),
    ]))
}

fn sound(a: &mut App, b: El) -> El {
    let mute = a.layer().is_some_and(|l| l.clip.mute);
    let fade = |a: &mut App, name: &str, inp: bool| {
        scrub(
            a,
            n(0, name, 0., 30., 0.02, " s").k(0.001),
            Rc::new(move |a| a.layer().map(|l| if inp { l.clip.fade_in } else { l.clip.fade_out })),
            Rc::new(move |a, v| live_layer(a, |l| {
                let v = v.min(l.dur());
                if inp {
                    l.clip.fade_in = v
                } else {
                    l.clip.fade_out = v
                }
            })),
        )
    };
    b.kid(&toggle("Silenciar", mute, |v| app(|a| a.edit_sel(|l| l.clip.mute = v))))
        .kid(&prop_row(a, "clip.volume", "Volumen", &[n(0, "Nivel", 0., 300., 1., "%").k(100.).bar()]))
        .kid(&prop_row(a, "clip.pan", "Balance", &[n(0, "Izq. / Der.", -100., 100., 1., "").k(100.).bar()]))
        .kid(&div("scrubs").kid(&fade(a, "Aparición", true)).kid(&fade(a, "Desvanecido", false)))
}

fn project(a: &mut App) -> El {
    let p = a.doc.clone();
    let mut b = div("pane").kid(&section("Proyecto"));
    if a.path.is_empty() {
        b = b
            .kid(&div("scrubs")
                .kid(&scrub(a, n(0, "Ancho", 16., 7680., 2., ""), Rc::new(|a| Some(a.doc.w)), Rc::new(|a, v| a.live(|p, _| p.w = v.round()))))
                .kid(&scrub(a, n(0, "Alto", 16., 7680., 2., ""), Rc::new(|a| Some(a.doc.h)), Rc::new(|a, v| a.live(|p, _| p.h = v.round())))))
            .kid(&select("Fotogramas por segundo", &home::FPS.map(|f| f.to_string()), home::FPS.iter().position(|f| (f - p.fps).abs() < 0.01).unwrap_or(3), |i| {
                app(|a| a.edit(|p, _| p.fps = home::FPS[i]))
            }))
            .kid(&swatch(a, "Fondo", Rc::new(|a| Some(a.doc.bg)), Rc::new(|a, c| a.live(|p, _| p.bg = c))));
    } else {
        b = b.kid(&el("p", "muted").text("Estás dentro de un grupo. Usa la ruta sobre el lienzo para volver a la escena."));
    }
    b = b.kid(&el("p", "muted").text(&format!("Duración: {} · {} capas", crate::timeline::clock(a.dur(), p.fps), a.scene().layers.len())));
    let miss: Vec<Media> = p.media.iter().filter(|m| m.missing).cloned().collect();
    if !miss.is_empty() {
        b = b.kid(&section("Archivos por ubicar"));
        for m in miss {
            let id = m.id;
            b = b.kid(&div("line").kid(&span("warn", &m.name)).kid(&btn("Elegir archivo", "btn").click(move || home::relink(id))));
        }
    }
    b.kid(&section("Guardar y compartir")).kid(&div("chips").kids(&[
        btn("Paquete del proyecto (.zip)", "btn").click(|| spawn(home::export_package())),
        btn("XML de Alight Motion", "btn").click(home::export_xml),
        btn("Atajos de teclado", "btn").click(|| {
            let (b, _) = super::sheet("Atajos de teclado", "");
            let mut t = el("dl", "keys");
            for (k, v) in [
                ("Espacio", "Reproducir o pausar"),
                ("← →", "Un fotograma (Mayús: diez)"),
                (",  .", "Fotograma clave anterior o siguiente"),
                ("S", "Dividir en el cabezal"),
                ("[  ]", "Recortar inicio o final"),
                ("Ctrl Z / Ctrl Mayús Z", "Deshacer / rehacer"),
                ("Ctrl C, X, V, D", "Copiar, cortar, pegar, duplicar"),
                ("Ctrl G / Ctrl Mayús G", "Agrupar / desagrupar"),
                ("Ctrl rueda", "Zoom del lienzo o de la línea de tiempo"),
                ("Mayús al arrastrar", "Restringir, o ajuste fino en controles"),
                ("Ctrl E", "Exportar"),
            ] {
                t = t.kid(&el("dt", "").text(k)).kid(&el("dd", "").text(v));
            }
            let _ = b.kid(&t);
        }),
    ]))
}
