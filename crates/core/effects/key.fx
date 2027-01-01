# Croma, mates y limpieza de alfa

@effect chroma "Croma (Chroma Key)" key
@param col color "Color de fondo" #00d030
@param tol float "Tolerancia" 28 0 100
@param soft float "Suavidad" 12 0 100
@param spill float "Quitar derrame" 60 0 100
@param choke float "Contraer mate" 0 -5 5
@param view enum "Ver" 0 Resultado|Mate
@common
fn uv(c: vec3f) -> vec2f {
  let y = luma(c);
  return vec2f((c.b - y) * 0.539, (c.r - y) * 0.635);
}
fn matte(p: vec2f) -> f32 {
  let c = smp(p);
  if (c.a < 0.004) { return 0.0; }
  // Distancia en el plano de crominancia (no depende de la luz).
  let d = distance(uv(unp(c)), uv(col.rgb));
  return smoothstep(tol * 0.006, (tol + soft + 0.1) * 0.006, d) * c.a;
}
@pass
fn fx(p: vec2f) -> vec4f { let m = matte(p); return vec4f(m); }
@pass
fn fx(p: vec2f) -> vec4f {
  // Mate con suavizado y contracción de borde.
  var m = smp(p).a; let r = max(abs(choke), 0.75) * 1.0;
  var s = m; var e = m;
  for (var i = 0; i < 8; i = i + 1) {
    let q = smp(p + rot(vec2f(r, 0.0), f32(i) * PI * 0.25)).a;
    s = s + q;
    if (choke > 0.0) { e = min(e, q); } else { e = max(e, q); }
  }
  m = select(mix(m, s / 9.0, 0.5), e, abs(choke) > 0.05);
  if (view > 0.5) { return vec4f(vec3f(m), 1.0); }
  let c = org(p); var o = unp(c);
  // Derrame: limita el canal dominante del fondo al promedio de los otros.
  let k = spill * 0.01;
  if (col.g >= col.r && col.g >= col.b) { o.g = mix(o.g, min(o.g, (o.r + o.b) * 0.5), k); }
  else if (col.b >= col.r) { o.b = mix(o.b, min(o.b, (o.r + o.g) * 0.5), k); }
  else { o.r = mix(o.r, min(o.r, (o.g + o.b) * 0.5), k); }
  return pre(o, min(m, c.a));
}
@end

@effect luma_key "Clave de luminancia" key
@param thr float "Umbral" 20 0 100
@param soft float "Suavidad" 15 0 100
@param inv enum "Eliminar" 0 Oscuros|Claros
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let l = luma(unp(c));
  var k = smoothstep(thr * 0.01 - soft * 0.005, thr * 0.01 + soft * 0.005 + 0.001, l);
  if (inv > 0.5) { k = 1.0 - k; }
  return c * k;
}
@end

@effect color_key "Clave de color" key
@param col color "Color" #ffffff
@param tol float "Tolerancia" 15 0 100
@param soft float "Suavidad" 8 0 100
@param inv bool "Invertir" 0
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let d = distance(unp(c), col.rgb) * 0.577;
  let k = smoothstep(tol * 0.01, (tol + soft) * 0.01 + 0.001, d);
  return c * mix(k, 1.0 - k, inv);
}
@end

@effect matte_edge "Ajustar borde de mate" key
@param amt float "Expandir / contraer" -2 -30 30
@param soft float "Suavizar" 2 0 30
@pad amt*1+soft*1
@pass
fn fx(p: vec2f) -> vec4f {
  let r = max(abs(amt), 0.01); var best = smp(p);
  for (var i = 0; i < 48; i = i + 1) {
    let q = smp(p + rot(vec2f(r * sqrt((f32(i) + 0.5) / 48.0), 0.0), f32(i) * 2.39996));
    if (amt > 0.0) { if (q.a > best.a) { best = q; } } else if (q.a < best.a) { best = best * (q.a / max(best.a, 1e-4)); }
  }
  return best;
}
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); if (soft < 0.05) { return c; }
  var a = c; 
  for (var i = 0; i < 24; i = i + 1) {
    a = a + smp(p + rot(vec2f(soft * sqrt((f32(i) + 0.5) / 24.0), 0.0), f32(i) * 2.39996));
  }
  a = a / 25.0;
  let k = smoothstep(0.35, 0.65, a.a);
  return select(a * (k / max(a.a, 1e-3)), c, c.a > 0.999 && a.a > 0.999);
}
@end

@effect alpha_op "Canal alfa" key
@param op enum "Operación" 0 Invertir|Desde luminancia|Opaco|Umbral
@param thr float "Umbral" 50 0 100
@param col color "Color de relleno" #ffffff
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p);
  if (op < 0.5) { return pre(col.rgb, 1.0 - c.a); }
  if (op < 1.5) { return pre(unp(c), luma(c.rgb)); }
  if (op < 2.5) { return over(c, vec4f(col.rgb, 1.0)); }
  return pre(unp(c), smoothstep(thr * 0.01 - 0.02, thr * 0.01 + 0.02, c.a));
}
@end

@effect shape_mask "Máscara de forma" key
@param form enum "Forma" 0 Elipse|Rectángulo
@param center point "Centro" 0 0
@param w float "Ancho" 400 0 4000
@param h float "Alto" 400 0 4000
@param ang angle "Giro" 0
@param feather float "Difuminar" 20 0 600
@param round float "Redondeo" 0 0 500
@param inv bool "Invertir" 0
@pass
fn fx(p: vec2f) -> vec4f {
  let q = rot(p - center, -radians(ang)); let b = max(vec2f(w, h) * 0.5, vec2f(0.5));
  var d = 0.0;
  if (form < 0.5) { let k = length(q / b); d = (k - 1.0) * k * min(b.x, b.y) / max(length(q / (b * b)) * min(b.x, b.y), 1e-4); }
  else { let r = min(round, min(b.x, b.y)); let e = abs(q) - b + r; d = length(max(e, vec2f(0.0))) + min(max(e.x, e.y), 0.0) - r; }
  let f = max(feather, px);
  let k = 1.0 - smoothstep(-f * 0.5, f * 0.5, d);
  return smp(p) * mix(k, 1.0 - k, inv);
}
@end

@effect crop "Recortar lados" key
@param l float "Izquierda %" 10 0 100
@param r float "Derecha %" 10 0 100
@param t float "Arriba %" 0 0 100
@param b float "Abajo %" 0 0 100
@param feather float "Difuminar" 0 0 400
@pass
fn fx(p: vec2f) -> vec4f {
  let q = (p + hs) / size * 100.0; let f = max(feather, px) / size * 100.0;
  let k = smoothstep(l, l + f.x, q.x) * smoothstep(r, r + f.x, 100.0 - q.x)
        * smoothstep(t, t + f.y, q.y) * smoothstep(b, b + f.y, 100.0 - q.y);
  return smp(p) * k;
}
@end
