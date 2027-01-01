//! Operaciones de línea de tiempo e historial de deshacer.

use crate::model::*;
use std::rc::Rc;

/// Acceso a la composición abierta: raíz o grupo anidado (ruta de ids).
pub fn comp<'a>(p: &'a Project, path: &[Id]) -> Scene<'a> {
    let mut s = Scene { layers: &p.layers, w: p.w, h: p.h };
    for id in path {
        match s.layers.iter().find(|l| l.id == *id).map(|l| &l.kind) {
            Some(Kind::Group(g)) => s = Scene { layers: &g.layers, w: g.w, h: g.h },
            _ => break,
        }
    }
    s
}
pub fn layers_mut<'a>(p: &'a mut Project, path: &[Id]) -> &'a mut Vec<Layer> {
    fn go<'a>(v: &'a mut Vec<Layer>, path: &[Id]) -> &'a mut Vec<Layer> {
        let Some((id, rest)) = path.split_first() else { return v };
        let Some(i) = v.iter().position(|l| l.id == *id && matches!(l.kind, Kind::Group(_))) else {
            return v;
        };
        match &mut v[i].kind {
            Kind::Group(g) => go(&mut g.layers, rest),
            _ => unreachable!(),
        }
    }
    go(&mut p.layers, path)
}
/// Desfase entre el tiempo global y el de la composición abierta.
pub fn offset(p: &Project, path: &[Id]) -> f64 {
    let mut ls = &p.layers;
    let mut o = 0.;
    for id in path {
        let Some(l) = ls.iter().find(|l| l.id == *id) else { break };
        o += l.start;
        match &l.kind {
            Kind::Group(g) => ls = &g.layers,
            _ => break,
        }
    }
    o
}
pub fn find<'a>(v: &'a [Layer], id: Id) -> Option<&'a Layer> {
    v.iter().find(|l| l.id == id)
}
pub fn find_mut<'a>(v: &'a mut [Layer], id: Id) -> Option<&'a mut Layer> {
    v.iter_mut().find(|l| l.id == id)
}
pub fn walk<'a>(v: &'a [Layer], f: &mut dyn FnMut(&'a Layer)) {
    for l in v {
        f(l);
        if let Kind::Group(g) = &l.kind {
            walk(&g.layers, f);
        }
    }
}

/// Asigna ids nuevos (capas, efectos y vínculos internos).
pub fn reid(p: &mut Project, ls: &mut [Layer]) {
    let map: Vec<(Id, Id)> = ls.iter().map(|l| (l.id, p.new_id())).collect();
    for (l, (_, n)) in ls.iter_mut().zip(&map) {
        l.id = *n;
        if let Some((_, q)) = l.parent.and_then(|o| map.iter().find(|m| m.0 == o)) {
            l.parent = Some(*q);
        }
        for e in &mut l.effects {
            e.id = p.new_id();
        }
        if let Kind::Group(g) = &mut l.kind {
            reid(p, &mut g.layers);
        }
    }
}

pub fn duplicate(p: &mut Project, path: &[Id], ids: &[Id]) -> Vec<Id> {
    let mut out = vec![];
    let src: Vec<Layer> =
        layers_mut(p, path).iter().filter(|l| ids.contains(&l.id)).cloned().collect();
    let first = layers_mut(p, path).iter().position(|l| ids.contains(&l.id)).unwrap_or(0);
    let mut c = src;
    reid(p, &mut c);
    for (i, l) in c.into_iter().enumerate() {
        out.push(l.id);
        layers_mut(p, path).insert(first + i, l);
    }
    out
}

pub fn delete(p: &mut Project, path: &[Id], ids: &[Id]) {
    let v = layers_mut(p, path);
    v.retain(|l| !ids.contains(&l.id));
    for l in v {
        if l.parent.is_some_and(|q| ids.contains(&q)) {
            l.parent = None;
        }
    }
}

/// Recorta el inicio sin mover el contenido en el tiempo.
pub fn trim_start(l: &mut Layer, t: f64) {
    let t = t.clamp(f64::NEG_INFINITY, l.end - MIN_DUR).max(0.);
    let d = t - l.start;
    if !l.clip.reverse && !l.clip.remap.animated() {
        l.clip.start += d * l.clip.speed;
    }
    l.each_prop_mut(&mut |_, p| p.shift(-d));
    if let Kind::Group(g) = &mut l.kind {
        for c in &mut g.layers {
            c.start -= d;
            c.end -= d;
        }
    }
    l.start = t;
    if l.clip.start < 0. {
        l.clip.start = 0.;
    }
}
pub fn trim_end(l: &mut Layer, t: f64) {
    let t = t.max(l.start + MIN_DUR);
    if l.clip.reverse {
        l.clip.start = (l.clip.start + (l.end - t) * l.clip.speed).max(0.);
    }
    l.end = t;
}

/// Divide las capas en `t`; devuelve los ids de las mitades derechas.
pub fn split(p: &mut Project, path: &[Id], ids: &[Id], t: f64) -> Vec<Id> {
    let mut out = vec![];
    for id in ids {
        let Some(i) = layers_mut(p, path).iter().position(|l| l.id == *id) else { continue };
        let l = layers_mut(p, path)[i].clone();
        if t <= l.start + MIN_DUR || t >= l.end - MIN_DUR {
            continue;
        }
        let mut r = vec![l];
        reid(p, &mut r);
        let mut r = r.pop().unwrap();
        trim_start(&mut r, t);
        r.clip.fade_in = 0.;
        out.push(r.id);
        let v = layers_mut(p, path);
        trim_end(&mut v[i], t);
        v[i].clip.fade_out = 0.;
        v.insert(i, r);
    }
    out
}

/// Agrupa capas en una composición del mismo tamaño; conserva el aspecto.
pub fn group(p: &mut Project, path: &[Id], ids: &[Id], mask: bool) -> Option<Id> {
    let (w, h) = {
        let c = comp(p, path);
        (c.w, c.h)
    };
    let id = p.new_id();
    let v = layers_mut(p, path);
    let at = v.iter().position(|l| ids.contains(&l.id))?;
    let mut inner: Vec<Layer> = vec![];
    let mut i = 0;
    while i < v.len() {
        if ids.contains(&v[i].id) {
            inner.push(v.remove(i));
        } else {
            i += 1;
        }
    }
    let s = inner.iter().map(|l| l.start).fold(f64::MAX, f64::min);
    let e = inner.iter().map(|l| l.end).fold(0., f64::max);
    let inside: Vec<Id> = inner.iter().map(|l| l.id).collect();
    for l in &mut inner {
        l.start -= s;
        l.end -= s;
        if l.parent.is_some_and(|q| !inside.contains(&q)) {
            l.parent = None;
        }
    }
    if mask {
        if let Some(l) = inner.first_mut() {
            l.blend = Blend::Mask;
        }
    }
    for l in v.iter_mut() {
        if l.parent.is_some_and(|q| inside.contains(&q)) {
            l.parent = None;
        }
    }
    let name = if mask { "Grupo de máscara" } else { "Grupo" };
    let g = Layer::new(id, name, Kind::Group(Group { w, h, layers: inner }), w / 2., h / 2., s, e);
    v.insert(at.min(v.len()), g);
    Some(id)
}

/// Deshace un grupo: mueve sus capas al nivel actual aplicando posición estática.
pub fn ungroup(p: &mut Project, path: &[Id], id: Id) -> Vec<Id> {
    let v = layers_mut(p, path);
    let Some(i) = v.iter().position(|l| l.id == id) else { return vec![] };
    if !matches!(v[i].kind, Kind::Group(_)) {
        return vec![];
    }
    let g = v.remove(i);
    let Kind::Group(c) = g.kind else { return vec![] };
    // Si el grupo está transformado, un nulo conserva la transformación.
    let plain = Transform::at(c.w / 2., c.h / 2.);
    let moved = g.tf != plain;
    let mut out = vec![];
    for (k, mut l) in c.layers.into_iter().enumerate() {
        l.start = (l.start + g.start).max(0.);
        l.end = (l.end + g.start).min(g.end).max(l.start + MIN_DUR);
        if moved && l.parent.is_none() {
            l.parent = Some(g.id);
        }
        out.push(l.id);
        v.insert(i + k, l);
    }
    if moved {
        let mut n = Layer::new(g.id, &g.name, Kind::Null, 0., 0., g.start, g.end);
        n.tf = g.tf;
        // El origen del grupo es su centro; el de sus capas, la esquina.
        n.tf.pivot.v[0] += c.w / 2.;
        n.tf.pivot.v[1] += c.h / 2.;
        for k in &mut n.tf.pivot.keys {
            k.v[0] += c.w / 2.;
            k.v[1] += c.h / 2.;
        }
        n.parent = g.parent;
        v.insert(i, n);
    }
    out
}

pub fn reorder(v: &mut Vec<Layer>, id: Id, to: usize) {
    if let Some(i) = v.iter().position(|l| l.id == id) {
        let l = v.remove(i);
        v.insert(to.min(v.len()), l);
    }
}

pub fn set_speed(l: &mut Layer, s: f64) {
    let s = s.clamp(0.05, 50.);
    let k = l.clip.speed / s;
    l.end = l.start + (l.dur() * k).max(MIN_DUR);
    l.clip.speed = s;
    l.each_prop_mut(&mut |_, p| p.scale_time(k));
}

/// Evita ciclos al vincular.
pub fn can_parent(v: &[Layer], child: Id, parent: Id) -> bool {
    let mut q = Some(parent);
    let mut n = 0;
    while let Some(i) = q {
        if i == child || n > v.len() {
            return false;
        }
        n += 1;
        q = find(v, i).and_then(|l| l.parent);
    }
    true
}

/// Copia apariencia (relleno, borde, efectos, fusión) entre capas.
pub fn paste_style(src: &Layer, dst: &mut Layer, next: &mut Id) {
    if src.media().is_none() && dst.media().is_none() {
        dst.fill = src.fill.clone();
    }
    dst.strokes = src.strokes.clone();
    dst.blend = src.blend;
    dst.tf.opacity = src.tf.opacity.clone();
    paste_effects(src, dst, next, true);
}
pub fn paste_effects(src: &Layer, dst: &mut Layer, next: &mut Id, replace: bool) {
    if replace {
        dst.effects.clear();
    }
    for e in &src.effects {
        *next += 1;
        dst.effects.push(Effect { id: *next, ..e.clone() });
    }
}

/// Instantes a los que se imantan los arrastres en la línea de tiempo.
pub fn snap_points(p: &Project, v: &[Layer], skip: &[Id], playhead: f64) -> Vec<f64> {
    let mut s = vec![0., playhead];
    for l in v.iter().filter(|l| !skip.contains(&l.id)) {
        s.push(l.start);
        s.push(l.end);
    }
    s.extend(&p.marks);
    s
}
pub fn snap_to(t: f64, pts: &[f64], tol: f64) -> Option<f64> {
    pts.iter()
        .copied()
        .filter(|p| (p - t).abs() <= tol)
        .min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))
}

/// Historial por instantáneas compartidas.
pub struct History {
    past: Vec<Rc<Project>>,
    future: Vec<Rc<Project>>,
    cap: usize,
}
impl Default for History {
    fn default() -> Self {
        History { past: vec![], future: vec![], cap: 120 }
    }
}
impl History {
    pub fn push(&mut self, before: Rc<Project>) {
        self.past.push(before);
        self.future.clear();
        if self.past.len() > self.cap {
            self.past.remove(0);
        }
    }
    pub fn undo(&mut self, now: Rc<Project>) -> Option<Rc<Project>> {
        let p = self.past.pop()?;
        self.future.push(now);
        Some(p)
    }
    pub fn redo(&mut self, now: Rc<Project>) -> Option<Rc<Project>> {
        let p = self.future.pop()?;
        self.past.push(now);
        Some(p)
    }
    pub fn can(&self) -> (bool, bool) {
        (!self.past.is_empty(), !self.future.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::Prop;
    fn proj() -> Project {
        let mut p = Project::new("t", "T", 1000., 500., 30.);
        for i in 0..3 {
            let id = p.new_id();
            let mut l = Layer::new(id, "r", Kind::Shape(Shape::new("rect", 100., 100.)), 100. * i as f64, 50., 0., 4000.);
            l.tf.pos.insert(1000., [0., 0., 0., 0.]);
            l.tf.pos.insert(3000., [100., 0., 0., 0.]);
            p.layers.push(l);
        }
        p
    }
    #[test]
    fn dividir_conserva_animacion() {
        let mut p = proj();
        let id = p.layers[1].id;
        let r = split(&mut p, &[], &[id], 2000.);
        let (a, b) = (find(&p.layers, id).unwrap(), find(&p.layers, r[0]).unwrap());
        assert_eq!((a.end, b.start, b.end), (2000., 2000., 4000.));
        assert_eq!(a.tf.pos.f(1999.9).round(), 50.);
        assert_eq!(b.tf.pos.f(500.), 75.);
        assert_eq!(b.clip.start, 2000.);
    }
    #[test]
    fn agrupar_y_desagrupar_mantiene_mundo() {
        let mut p = proj();
        let ids: Vec<Id> = p.layers.iter().take(2).map(|l| l.id).collect();
        let m0 = comp(&p, &[]).world(&p.layers[0], 1500.);
        let g = group(&mut p, &[], &ids, false).unwrap();
        assert_eq!(p.layers.len(), 2);
        find_mut(&mut p.layers, g).unwrap().tf.pos.v[0] += 40.;
        ungroup(&mut p, &[], g);
        let l = find(&p.layers, ids[0]).unwrap();
        let m1 = comp(&p, &[]).world(l, 1500.);
        assert!((m1.0[12] - m0.0[12] - 40.).abs() < 1e-9, "{} {}", m1.0[12], m0.0[12]);
    }
    #[test]
    fn duplicar_reasigna_ids_y_padres() {
        let mut p = proj();
        let (a, b) = (p.layers[0].id, p.layers[1].id);
        p.layers[0].parent = Some(b);
        let d = duplicate(&mut p, &[], &[a, b]);
        assert_eq!(find(&p.layers, d[0]).unwrap().parent, Some(d[1]));
        assert!(!can_parent(&p.layers, b, a));
        delete(&mut p, &[], &[b]);
        assert_eq!(find(&p.layers, a).unwrap().parent, None);
    }
    #[test]
    fn velocidad_escala_claves() {
        let mut p = proj();
        set_speed(&mut p.layers[0], 2.);
        assert_eq!(p.layers[0].end, 2000.);
        assert_eq!(p.layers[0].tf.pos.keys[1].t, 1500.);
    }
    #[test]
    fn historial() {
        let mut h = History::default();
        let a = Rc::new(proj());
        let mut b = (*a).clone();
        b.title = "B".into();
        h.push(a.clone());
        let b = Rc::new(b);
        let u = h.undo(b.clone()).unwrap();
        assert_eq!(u.title, "T");
        assert_eq!(h.redo(u).unwrap().title, "B");
        let _ = Prop::one(0.);
    }
}
