# Desenfoques. Formato descrito en docs/EFECTOS.md

@effect blur_gauss "Desenfoque gaussiano" blur
@param radius float "Intensidad" 20 0 300
@param dir enum "Dirección" 0 Ambas|Horizontal|Vertical
@param edge bool "Extender bordes" 0
@pad radius*1
@common
fn gauss(p: vec2f, d: vec2f, r: f32) -> vec4f {
  let n = clamp(i32(ceil(r / px)), 1, 24);
  let st = r / f32(n);
  var c = vec4f(0.0); var w = 0.0;
  for (var i = -n; i <= n; i = i + 1) {
    let x = f32(i) / f32(n);
    let k = exp(-4.0 * x * x);
    let q = p + d * f32(i) * st;
    if (edge > 0.5) { c = c + k * smp_clamp(q); } else { c = c + k * smp(q); }
    w = w + k;
  }
  return c / w;
}
@pass auto:radius
fn fx(p: vec2f) -> vec4f {
  if (radius < 0.05 || dir > 1.5) { return smp(p); }
  return gauss(p, vec2f(1.0, 0.0), radius);
}
@pass auto:radius
fn fx(p: vec2f) -> vec4f {
  if (radius < 0.05) { return org(p); }
  if (dir > 0.5 && dir < 1.5) { return smp(p); }
  return gauss(p, vec2f(0.0, 1.0), radius);
}
@end

@effect blur_dir "Desenfoque direccional" blur
@param len float "Longitud" 60 0 600
@param ang angle "Ángulo" 0
@param fall enum "Perfil" 0 Uniforme|Suave|Estela
@pad len*0.5
@pass
fn fx(p: vec2f) -> vec4f {
  let d = rot(vec2f(1.0, 0.0), radians(ang)) * len;
  var c = vec4f(0.0); var w = 0.0;
  let j = hash21(p / px) - 0.5;
  for (var i = 0; i < 48; i = i + 1) {
    let x = (f32(i) + 0.5 + j) / 48.0 - 0.5;
    var k = 1.0;
    if (fall > 1.5) { k = 0.5 - x; } else if (fall > 0.5) { k = exp(-12.0 * x * x); }
    c = c + k * smp(p + d * x); w = w + k;
  }
  return c / w;
}
@end

@effect blur_zoom "Desenfoque de zoom" blur
@param amt float "Intensidad" 25 0 100
@param center point "Centro" 0 0
@pad amt*2
@pass
fn fx(p: vec2f) -> vec4f {
  let d = (p - center) * amt * 0.01;
  var c = vec4f(0.0);
  let j = hash21(p / px) - 0.5;
  for (var i = 0; i < 48; i = i + 1) {
    c = c + smp(p - d * ((f32(i) + 0.5 + j) / 48.0 - 0.3));
  }
  return c / 48.0;
}
@end

@effect blur_spin "Desenfoque giratorio" blur
@param amt angle "Giro" 20
@param center point "Centro" 0 0
@pass
fn fx(p: vec2f) -> vec4f {
  let v = p - center;
  var c = vec4f(0.0);
  let j = hash21(p / px) - 0.5;
  for (var i = 0; i < 48; i = i + 1) {
    c = c + smp(center + rot(v, radians(amt) * ((f32(i) + 0.5 + j) / 48.0 - 0.5)));
  }
  return c / 48.0;
}
@end

@effect blur_lens "Desenfoque de lente" blur
@param radius float "Radio" 24 0 120
@param blades float "Láminas del diafragma" 6 3 12
@param turn angle "Giro del diafragma" 0
@param boost float "Brillo de luces" 40 0 100
@pad radius*1
@pass
fn fx(p: vec2f) -> vec4f {
  if (radius < 0.05) { return smp(p); }
  var c = vec4f(0.0); var w = 0.0;
  let n = floor(blades + 0.5); let st = TAU / n;
  let j = hash21(p / px) * 0.6;
  for (var i = 0; i < 96; i = i + 1) {
    // Espiral áurea limitada al polígono del diafragma.
    let a = f32(i) * 2.39996323 + j;
    var r = sqrt((f32(i) + 0.5) / 96.0);
    let b = a - radians(turn);
    r = r * cos(st * 0.5) / cos(b - st * floor(b / st + 0.5));
    let s = smp(p + vec2f(cos(a), sin(a)) * r * radius);
    let k = 1.0 + boost * 0.12 * pow(luma(s.rgb), 4.0);
    c = c + s * k; w = w + k;
  }
  return c / w;
}
@end

@effect blur_tilt "Foco inclinado" blur
@param radius float "Desenfoque" 24 0 120
@param center point "Centro" 0 0
@param ang angle "Ángulo" 0
@param band float "Zona nítida" 120 0 2000
@param soft float "Transición" 200 1 2000
@common
fn amount(p: vec2f) -> f32 {
  let y = abs(rot(p - center, -radians(ang)).y);
  return smoothstep(0.0, 1.0, (y - band * 0.5) / soft) * radius;
}
fn line_blur(p: vec2f, d: vec2f) -> vec4f {
  let r = amount(p);
  if (r < 0.3) { return smp(p); }
  var c = vec4f(0.0); var w = 0.0;
  for (var i = -16; i <= 16; i = i + 1) {
    let x = f32(i) / 16.0; let k = exp(-4.0 * x * x);
    c = c + k * smp_clamp(p + d * x * r); w = w + k;
  }
  return c / w;
}
@pass
fn fx(p: vec2f) -> vec4f { return line_blur(p, vec2f(1.0, 0.0)); }
@pass
fn fx(p: vec2f) -> vec4f { return line_blur(p, vec2f(0.0, 1.0)); }
@end

@effect sharpen "Enfocar" blur
@param amt float "Intensidad" 60 0 400
@param radius float "Radio" 2 0.5 20
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p);
  var b = vec4f(0.0);
  for (var i = 0; i < 12; i = i + 1) {
    let a = f32(i) * 2.39996; let r = sqrt((f32(i) + 0.5) / 12.0) * radius;
    b = b + smp_clamp(p + vec2f(cos(a), sin(a)) * r);
  }
  b = b / 12.0;
  let o = c.rgb + (c.rgb - b.rgb) * amt * 0.01;
  return vec4f(clamp(o, vec3f(0.0), vec3f(c.a)), c.a);
}
@end

@effect blur_smart "Suavizar superficie" blur
@param radius float "Radio" 10 1 60
@param thr float "Umbral" 18 1 100
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p);
  var o = vec4f(0.0); var w = 0.0;
  let s = thr * 0.01;
  for (var i = 0; i < 56; i = i + 1) {
    let a = f32(i) * 2.39996; let r = sqrt((f32(i) + 0.5) / 56.0) * radius;
    let q = smp_clamp(p + vec2f(cos(a), sin(a)) * r);
    let d = q - c; let k = exp(-dot(d, d) / (2.0 * s * s));
    o = o + q * k; w = w + k;
  }
  return o / max(w, 1e-4);
}
@end
