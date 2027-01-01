# Estilizar: reinterpretan la imagen (tramas, tinta, señal dañada, película…).
# `sob(p, e)` devuelve la fuerza de borde (Sobel) sobre luminancia y alfa.

@effect pixelate "Pixelar" stylize
@param cell float "Tamaño de píxel" 24 1 300
@param form enum "Forma" 0 Cuadrado|Círculo|Rombo
@param gap float "Separación (%)" 0 0 90
@common
// Muestra con borde extendido para que las celdas del límite no se oscurezcan.
fn sbd(p: vec2f) -> vec4f { return smp(clamp(p, U.src.xy + 0.5, U.src.xy + U.src.zw - 0.5)); }
@pass
fn fx(p: vec2f) -> vec4f {
  let c = max(cell, px);
  let i = floor((p + hs) / c); let o = i * c - hs;
  var s = vec4f(0.0);
  for (var k = 0; k < 16; k = k + 1) {
    s = s + sbd(o + (vec2f(f32(k % 4), f32(k / 4)) + 0.5) * c * 0.25);
  }
  let f = abs(p - o - c * 0.5) / c; let h = 0.5 * (1.0 - gap * 0.01);
  if (form < 0.5 && gap < 0.1) { return s / 16.0; }
  var d = max(f.x, f.y) - h;
  if (form > 1.5) { d = (f.x + f.y - h) * 0.7071; } else if (form > 0.5) { d = length(f) - h; }
  return s / 16.0 * clamp(0.5 - d * c / px, 0.0, 1.0);
}
@end

@effect hexagons "Mosaico hexagonal" stylize
@param cell float "Tamaño" 40 4 400
@param gap float "Junta (%)" 8 0 80
@param joint color "Color de junta" #12141cff
@param bevel float "Relieve" 25 0 100
@common
// Muestra con borde extendido para que las celdas del límite no se oscurezcan.
fn sbd(p: vec2f) -> vec4f { return smp(clamp(p, U.src.xy + 0.5, U.src.xy + U.src.zw - 0.5)); }
@pass
fn fx(p: vec2f) -> vec4f {
  let c = max(cell, px * 2.0); let l = vec2f(1.0, 1.7320508); let q = p / c;
  // Dos redes rectangulares intercaladas forman la red hexagonal.
  let a = floor(q / l + 0.5) * l; let b = (floor(q / l) + 0.5) * l;
  let m = select(b, a, dot(q - a, q - a) < dot(q - b, q - b));
  let d = q - m; let e = abs(d);
  let t = 0.5 - max(e.x, dot(e, vec2f(0.5, 0.8660254)));
  var s = sbd(m * c);
  for (var k = 0; k < 6; k = k + 1) { s = s + sbd((m + rot(vec2f(0.32, 0.0), f32(k) * PI / 3.0)) * c); }
  s = s / 7.0;
  let lit = 1.0 - dot(d, vec2f(0.5, 0.86)) * bevel * 0.014;
  let col = clamp(s.rgb * lit, vec3f(0.0), vec3f(s.a));
  let k = clamp((gap * 0.005 - t) * c / px + 0.5, 0.0, 1.0) * step(0.01, gap) * joint.a;
  return vec4f(mix(col, joint.rgb * s.a, k), s.a);
}
@end

@effect crystal "Cristalizar" stylize
@param cell float "Tamaño" 52 5 500
@param jit float "Irregularidad" 90 0 100
@param evo float "Evolución" 0 -100 100
@param gap float "Grosor de junta" 0 0 30
@param joint color "Color de junta" #0c0d12ff
@param bevel float "Facetas" 30 0 100
@common
// Muestra con borde extendido para que las celdas del límite no se oscurezcan.
fn sbd(p: vec2f) -> vec4f { return smp(clamp(p, U.src.xy + 0.5, U.src.xy + U.src.zw - 0.5)); }
@pass
fn fx(p: vec2f) -> vec4f {
  let c = max(cell, px * 2.0); let q = p / c; let i = floor(q);
  let sd = fract(seed * 0.618034) * 77.0;
  var d1 = 1e9; var d2 = 1e9; var m = q; var n = q; var h = 0.0;
  for (var k = 0; k < 9; k = k + 1) {
    let g = i + vec2f(f32(k % 3) - 1.0, f32(k / 3) - 1.0);
    let r = hash22(g + sd);
    let o = g + 0.5 + (r - 0.5) * jit * 0.007 + sin(TAU * (r.yx + evo * 0.25)) * jit * 0.0015;
    let d = dot(o - q, o - q);
    if (d < d1) { d2 = d1; n = m; d1 = d; m = o; h = r.x; } else if (d < d2) { d2 = d; n = o; }
  }
  var s = sbd(m * c) * 2.0;
  for (var k = 0; k < 4; k = k + 1) { s = s + sbd((m + rot(vec2f(0.22, 0.0), f32(k) * PI * 0.5 + 0.6)) * c); }
  s = s / 6.0;
  let lit = 1.0 + ((h - 0.5) * 0.5 + dot(m - q, vec2f(0.4, 0.7))) * bevel * 0.01;
  let col = clamp(s.rgb * lit, vec3f(0.0), vec3f(s.a));
  // Distancia a la mediatriz entre los dos centros más próximos.
  let e = (d2 - d1) * 0.5 / max(length(n - m), 1e-3) * c;
  let k = clamp((gap * 0.5 - e) / px + 0.5, 0.0, 1.0) * step(0.01, gap) * joint.a;
  return vec4f(mix(col, joint.rgb * s.a, k), s.a);
}
@end

@effect led "Matriz de puntos" stylize
@param cell float "Separación" 16 3 200
@param fill float "Tamaño del punto (%)" 82 5 140
@param form enum "Forma" 0 Círculo|Cuadrado|Rombo|Cruz
@param react float "Reacción al brillo" 40 0 100
@param gain float "Brillo (%)" 120 0 400
@param back color "Fondo" #08090eff
@pass
fn fx(p: vec2f) -> vec4f {
  let c = max(cell, px * 2.0);
  let m = (floor(p / c) + 0.5) * c;
  var s = vec4f(0.0);
  for (var k = 0; k < 4; k = k + 1) { s = s + smp(m + rot(vec2f(0.3 * c, 0.0), f32(k) * PI * 0.5 + 0.785)); }
  s = s * 0.25;
  let f = abs(p - m) / c;
  let r = fill * 0.005 * mix(1.0, sqrt(clamp(luma(unp(s)), 0.0, 1.0)), react * 0.01);
  var d = length(f) - r;
  if (form > 2.5) { d = max(min(f.x, f.y) - r * 0.34, max(f.x, f.y) - r); }
  else if (form > 1.5) { d = (f.x + f.y - r) * 0.7071; }
  else if (form > 0.5) { d = max(f.x, f.y) - r; }
  let k = clamp(0.5 - d * c / px, 0.0, 1.0);
  let dot_c = vec4f(min(s.rgb * gain * 0.01, vec3f(s.a)), s.a) * k;
  return over(dot_c, vec4f(back.rgb * back.a, back.a) * s.a);
}
@end

@effect ascii "Caracteres" stylize
@param cell float "Tamaño" 16 6 120
@param usec bool "Color original" 1
@param ink color "Color de texto" #7dffb0ff
@param back color "Fondo" #07090dff
@param gain float "Contraste" 120 20 300
@param inv bool "Invertir" 0
@common
// Signos propios de 5×5: un bit por punto, fila a fila.
fn glyph(l: f32) -> u32 {
  if (l < 0.07) { return 0u; }
  if (l < 0.16) { return 4194304u; }
  if (l < 0.26) { return 131200u; }
  if (l < 0.36) { return 14336u; }
  if (l < 0.47) { return 145536u; }
  if (l < 0.58) { return 18157905u; }
  if (l < 0.69) { return 15255086u; }
  if (l < 0.80) { return 11512810u; }
  if (l < 0.91) { return 15587182u; }
  return 33423231u;
}
@pass
fn fx(p: vec2f) -> vec4f {
  let c = max(cell, px * 6.0);
  let o = floor(p / c) * c;
  var s = vec4f(0.0);
  for (var k = 0; k < 9; k = k + 1) { s = s + smp(o + (vec2f(f32(k % 3), f32(k / 3)) + 0.5) * c / 3.0); }
  s = s / 9.0;
  let u = unp(s);
  var l = clamp((luma(u) - 0.5) * gain * 0.01 + 0.5, 0.0, 1.0);
  if (inv > 0.5) { l = 1.0 - l; }
  // Celda de 6×6 puntos: el signo más un punto de aire.
  let g = (p - o) / c * 6.0 - 0.5; let i = vec2i(floor(g));
  var on = 0.0;
  if (i.x >= 0 && i.x < 5 && i.y >= 0 && i.y < 5) {
    on = f32((glyph(l) >> u32(i.y * 5 + i.x)) & 1u);
    let f = abs(fract(g) - 0.5);
    on = on * clamp((0.47 - max(f.x, f.y)) * c / (6.0 * px) + 0.5, 0.0, 1.0);
  }
  var t = ink;
  if (usec > 0.5) { t = vec4f(clamp(u / max(max(u.r, max(u.g, u.b)), 0.05) * (0.55 + 0.45 * l), vec3f(0.0), vec3f(1.0)), 1.0); }
  return over(pre(t.rgb, t.a * on), pre(back.rgb, back.a)) * s.a;
}
@end

@effect halftone "Medios tonos" stylize
@param cell float "Tamaño de trama" 14 3 200
@param ang angle "Ángulo" 45
@param gain float "Contraste" 120 20 300
@param ink color "Tinta" #14151aff
@param paper color "Papel" #f6f1e6ff
@param usec bool "Tinta con color original" 0
@param inv bool "Invertir" 0
@pass
fn fx(p: vec2f) -> vec4f {
  let c = max(cell, px * 2.0); let a = radians(ang);
  let q = rot(p, -a) / c; let i = floor(q);
  var cov = 0.0; var col = ink.rgb;
  for (var k = 0; k < 9; k = k + 1) {
    let g = i + vec2f(f32(k % 3) - 0.5, f32(k / 3) - 0.5);
    let s = smp(rot(g * c, a)); let u = unp(s);
    var l = clamp((luma(u) - 0.5) * gain * 0.01 + 0.5, 0.0, 1.0);
    if (inv > 0.5) { l = 1.0 - l; }
    let v = 1.0 - l; let r = sqrt(v) * (0.56 + 0.17 * v * v * v * v) * step(0.01, s.a);
    let d = clamp((r - distance(q, g)) * c / px + 0.5, 0.0, 1.0) * step(0.01, r);
    if (d > cov) { cov = d; if (usec > 0.5) { col = u; } }
  }
  return over(pre(col, ink.a * cov), pre(paper.rgb, paper.a)) * smp(p).a;
}
@end

@effect halftone_cmyk "Medios tonos CMYK" stylize
@param cell float "Tamaño de trama" 12 3 120
@param turn angle "Giro de tramas" 0
@param gain float "Cobertura (%)" 100 20 200
@param amt float "Mezcla (%)" 100 0 100
@param paper color "Papel" #fbf8efff
@pass
fn fx(p: vec2f) -> vec4f {
  let c = max(cell, px * 2.0); let src = smp(p);
  var ink = vec4f(0.0);
  for (var n = 0; n < 4; n = n + 1) {
    var a = 15.0; var w = vec4f(1.0, 0.0, 0.0, 0.0);
    if (n == 1) { a = 75.0; w = vec4f(0.0, 1.0, 0.0, 0.0); }
    if (n == 2) { a = 0.0; w = vec4f(0.0, 0.0, 1.0, 0.0); }
    if (n == 3) { a = 45.0; w = vec4f(0.0, 0.0, 0.0, 1.0); }
    a = radians(a + turn);
    let q = rot(p, -a) / c; let i = floor(q);
    var cov = 0.0;
    for (var k = 0; k < 9; k = k + 1) {
      let g = i + vec2f(f32(k % 3) - 0.5, f32(k / 3) - 0.5);
      let s = smp(rot(g * c, a)); let u = unp(s);
      let bk = 1.0 - max(u.r, max(u.g, u.b));
      let t = vec4f((1.0 - u - bk) / max(1.0 - bk, 1e-3), bk);
      let v = clamp(dot(t, w) * gain * 0.01, 0.0, 1.0);
      let r = sqrt(v) * (0.56 + 0.17 * v * v * v * v) * step(0.01, s.a);
      cov = max(cov, clamp((r - distance(q, g)) * c / px + 0.5, 0.0, 1.0) * step(0.02, r));
    }
    ink = ink + w * cov;
  }
  let sub = mix(vec3f(1.0), vec3f(0.02, 0.63, 0.87), ink.x) * mix(vec3f(1.0), vec3f(0.89, 0.06, 0.48), ink.y)
    * mix(vec3f(1.0), vec3f(1.0, 0.90, 0.05), ink.z) * mix(1.0, 0.09, ink.w);
  return mix(src, pre(paper.rgb * sub, src.a), amt * 0.01);
}
@end

@effect engrave "Grabado" stylize
@param gap float "Separación" 9 2 100
@param ang angle "Ángulo" 30
@param wave float "Ondulación" 6 0 100
@param gain float "Contraste" 120 20 300
@param ink color "Tinta" #1b2430ff
@param paper color "Papel" #f3ecdcff
@pass
fn fx(p: vec2f) -> vec4f {
  let g = max(gap, px * 2.0); let q = rot(p, -radians(ang));
  let y = q.y + sin(q.x / (g * 9.0) * TAU) * wave;
  var s = vec4f(0.0);
  for (var k = 0; k < 5; k = k + 1) { s = s + smp(p + rot(vec2f(g * 0.5, 0.0), f32(k) * TAU / 5.0)); }
  let l = clamp((luma(unp(s)) - 0.5) * gain * 0.01 + 0.5, 0.0, 1.0);
  // El grosor de la línea sigue a la oscuridad de la zona.
  let d = abs(fract(y / g) - 0.5);
  let k = clamp(((1.0 - l) * 0.56 - 0.03 - d) * g / px + 0.5, 0.0, 1.0);
  return over(pre(ink.rgb, ink.a * k), pre(paper.rgb, paper.a)) * smp(p).a;
}
@end

@effect posterize "Posterizar" stylize
@param lev float "Niveles" 5 2 32
@param soft float "Suavidad" 5 0 100
@param kind enum "Modo" 0 Por canal|Luminosidad
@pass
fn fx(p: vec2f) -> vec4f {
  let s = smp(p); let u = unp(s); let n = max(floor(lev + 0.5), 2.0) - 1.0;
  let l = luma(u);
  let v = select(u, vec3f(l), kind > 0.5) * n;
  let h = max(soft * 0.005, 0.004);
  let q = (floor(v) + smoothstep(vec3f(0.5 - h), vec3f(0.5 + h), fract(v))) / n;
  let o = select(q, u * q.x / max(l, 1e-3), kind > 0.5);
  return pre(clamp(o, vec3f(0.0), vec3f(1.0)), s.a);
}
@end

@effect threshold "Umbral" stylize
@param thr float "Umbral" 45 0 100
@param soft float "Suavidad" 3 0 100
@param dark color "Color oscuro" #15171fff
@param lit color "Color claro" #f4f4f0ff
@pass
fn fx(p: vec2f) -> vec4f {
  let s = smp(p); let h = max(soft * 0.005, 0.003); let t = thr * 0.01;
  let k = smoothstep(t - h, t + h, luma(unp(s)));
  return mix(pre(dark.rgb, dark.a), pre(lit.rgb, lit.a), k) * s.a;
}
@end

@effect dither "Tramado" stylize
@param cell float "Tamaño de punto" 4 1 40
@param lev float "Niveles" 2 2 16
@param kind enum "Color" 0 Dos colores|Original
@param dark color "Color oscuro" #1a1c2cff
@param lit color "Color claro" #f2e9d0ff
@param gain float "Contraste" 110 20 300
@common
// Umbral de Bayer 8×8 obtenido intercalando los bits de x^y e y.
fn bayer(c: vec2f) -> f32 {
  let x = u32(c.x - floor(c.x / 8.0) * 8.0); let y = u32(c.y - floor(c.y / 8.0) * 8.0);
  var v = 0u;
  for (var b = 0u; b < 3u; b = b + 1u) {
    let i = (x >> b) & 1u; let j = (y >> b) & 1u;
    v = v | (((i ^ j) * 2u + j) << (2u * (2u - b)));
  }
  return (f32(v) + 0.5) / 64.0;
}
@pass
fn fx(p: vec2f) -> vec4f {
  let c = max(cell, px); let i = floor((p + hs) / c);
  let s = smp((i + 0.5) * c - hs);
  let n = max(floor(lev + 0.5), 2.0) - 1.0; let b = bayer(i);
  let u = clamp((unp(s) - 0.5) * gain * 0.01 + 0.5, vec3f(0.0), vec3f(1.0));
  if (kind > 0.5) { return pre(min(floor(u * n + b) / n, vec3f(1.0)), s.a); }
  let k = min(floor(luma(u) * n + b) / n, 1.0);
  return mix(pre(dark.rgb, dark.a), pre(lit.rgb, lit.a), k) * s.a;
}
@end

@effect edges "Contornos" stylize
@param thick float "Grosor" 1.5 0.5 12
@param gain float "Sensibilidad" 130 0 600
@param thr float "Umbral" 8 0 100
@param kind enum "Mostrar" 0 Sobre fondo|Sobre la imagen|Solo líneas
@param usec bool "Color original" 0
@param ink color "Color de línea" #ffffffff
@param back color "Fondo" #0d0f16ff
@common
fn lua(p: vec2f) -> vec2f { let s = smp_clamp(p); return vec2f(luma(s.rgb), s.a); }
fn sob(p: vec2f, w: f32) -> f32 {
  let e = max(w, px);
  let a = lua(p + vec2f(-e, -e)); let b = lua(p + vec2f(0.0, -e)); let c = lua(p + vec2f(e, -e));
  let d = lua(p + vec2f(-e, 0.0)); let f = lua(p + vec2f(e, 0.0));
  let g = lua(p + vec2f(-e, e)); let h = lua(p + vec2f(0.0, e)); let i = lua(p + vec2f(e, e));
  let x = c + 2.0 * f + i - a - 2.0 * d - g; let y = g + 2.0 * h + i - a - 2.0 * b - c;
  let m = sqrt(x * x + y * y) * 0.5;
  return max(m.x, m.y);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let s = smp(p); let t = thr * 0.01;
  let e = smoothstep(t, t + 0.35, sob(p, thick) * gain * 0.01);
  var col = ink.rgb;
  if (usec > 0.5) { let u = unp(s); col = u / max(max(u.r, max(u.g, u.b)), 0.1); }
  let l = pre(clamp(col, vec3f(0.0), vec3f(1.0)), e * ink.a) * s.a;
  if (kind > 1.5) { return l; }
  if (kind > 0.5) { return l + s * (1.0 - e * ink.a); }
  return l + pre(back.rgb, back.a) * s.a * (1.0 - e * ink.a);
}
@end

@effect neon_lines "Líneas de neón" stylize
@param thick float "Grosor" 2 0.5 12
@param gain float "Sensibilidad" 130 0 600
@param radius float "Resplandor" 22 0 150
@param glow float "Intensidad (%)" 140 0 400
@param keep float "Imagen de fondo (%)" 12 0 100
@param usec bool "Color original" 1
@param ink color "Color de neón" #28e0ffff
@pad radius*1
@common
fn ocl(p: vec2f) -> vec4f { return org(clamp(p, -hs + 0.5, hs - 0.5)); }
fn lumo(p: vec2f) -> vec2f { let s = ocl(p); return vec2f(luma(s.rgb), s.a); }
// Bordes de la entrada original, coloreados y premultiplicados.
fn core(p: vec2f) -> vec4f {
  let s = org(p); let e = max(thick, px);
  if (s.a < 0.002) { return vec4f(0.0); }
  let a = lumo(p + vec2f(-e, -e)); let b = lumo(p + vec2f(0.0, -e)); let c = lumo(p + vec2f(e, -e));
  let d = lumo(p + vec2f(-e, 0.0)); let f = lumo(p + vec2f(e, 0.0));
  let g = lumo(p + vec2f(-e, e)); let h = lumo(p + vec2f(0.0, e)); let i = lumo(p + vec2f(e, e));
  let x = c + 2.0 * f + i - a - 2.0 * d - g; let y = g + 2.0 * h + i - a - 2.0 * b - c;
  let m = sqrt(x * x + y * y) * 0.5;
  let k = smoothstep(0.08, 0.6, max(m.x, m.y) * gain * 0.01) * s.a;
  var col = ink.rgb;
  if (usec > 0.5) { let u = unp(s); let v = max(u.r, max(u.g, u.b)); let w = min(u.r, min(u.g, u.b)); col = mix(vec3f(0.85), (u - w * 0.8) / max(v - w * 0.8, 0.05), smoothstep(0.02, 0.2, v - w)); }
  return pre(clamp(col, vec3f(0.0), vec3f(1.0)), k);
}
fn blur_line(p: vec2f, d: vec2f) -> vec4f {
  var c = vec4f(0.0); var w = 0.0;
  for (var i = -16; i <= 16; i = i + 1) {
    let x = f32(i) / 16.0; let k = exp(-4.0 * x * x);
    c = c + smp(p + d * x * radius) * k; w = w + k;
  }
  return c / w;
}
@pass auto:radius
fn fx(p: vec2f) -> vec4f { return core(p); }
@pass auto:radius
fn fx(p: vec2f) -> vec4f { return blur_line(p, vec2f(1.0, 0.0)); }
@pass
fn fx(p: vec2f) -> vec4f {
  let c = core(p); let b = blur_line(p, vec2f(0.0, 1.0)) * glow * 0.014;
  let s = org(p);
  let light = c.rgb + vec3f(c.a * 0.35) * c.a + b.rgb;
  let o = min(s.rgb * keep * 0.01 + light, vec3f(1.0));
  return vec4f(o, max(s.a, max(o.r, max(o.g, o.b))));
}
@end

@effect sketch "Boceto a lápiz" stylize
@param gap float "Separación del trazo" 7 2 60
@param amt float "Sombreado" 75 0 100
@param line float "Contorno" 110 0 400
@param thick float "Grosor" 1.3 0.5 8
@param rough float "Irregularidad" 50 0 100
@param ink color "Lápiz" #2a2b33ff
@param paper color "Papel" #f7f4ecff
@common
fn lua(p: vec2f) -> vec2f { let s = smp_clamp(p); return vec2f(luma(s.rgb), s.a); }
fn sob(p: vec2f, w: f32) -> f32 {
  let e = max(w, px);
  let a = lua(p + vec2f(-e, -e)); let b = lua(p + vec2f(0.0, -e)); let c = lua(p + vec2f(e, -e));
  let d = lua(p + vec2f(-e, 0.0)); let f = lua(p + vec2f(e, 0.0));
  let g = lua(p + vec2f(-e, e)); let h = lua(p + vec2f(0.0, e)); let i = lua(p + vec2f(e, e));
  let x = c + 2.0 * f + i - a - 2.0 * d - g; let y = g + 2.0 * h + i - a - 2.0 * b - c;
  let m = sqrt(x * x + y * y) * 0.5;
  return max(m.x, m.y);
}
fn hatch(p: vec2f, a: f32, g: f32, w: f32) -> f32 {
  let q = rot(p, a);
  let y = q.y / g + (noise(vec2f(q.x / (g * 7.0), q.y / g * 0.35)) - 0.5) * rough * 0.012;
  let d = abs(fract(y) - 0.5);
  let press = 0.65 + 0.35 * noise(vec2f(q.x / (g * 2.5), floor(y) * 3.7));
  return clamp((w - d) * g / max(px, g * 0.12) + 0.5, 0.0, 1.0) * press;
}
@pass
fn fx(p: vec2f) -> vec4f {
  let s = smp(p); if (s.a < 0.002) { return vec4f(0.0); }
  let g = max(gap, px * 2.0);
  let w = (vec2f(noise(p / 9.0), noise(p / 9.0 + 51.0)) - 0.5) * rough * 0.03;
  let l = luma(unp(smp_clamp(p + w)));
  var k = 0.0;
  k = max(k, hatch(p, 0.72, g, 0.28) * smoothstep(0.78, 0.5, l));
  k = max(k, hatch(p, -0.8, g, 0.28) * smoothstep(0.52, 0.28, l));
  k = max(k, hatch(p, 0.05, g * 0.85, 0.32) * smoothstep(0.3, 0.1, l));
  let e = smoothstep(0.1, 0.6, sob(p + w, thick) * line * 0.01);
  let grain = 0.82 + 0.18 * noise(p * 0.9);
  k = clamp(max(k * amt * 0.01, e) * grain, 0.0, 1.0);
  return over(pre(ink.rgb, ink.a * k), pre(paper.rgb * (0.97 + 0.03 * noise(p * 0.5)), paper.a)) * s.a;
}
@end

@effect comic "Cómic" stylize
@param lev float "Niveles de color" 4 2 12
@param sat float "Saturación (%)" 135 0 300
@param dots float "Trama de sombras" 55 0 100
@param cell float "Tamaño de trama" 9 3 80
@param thick float "Grosor de tinta" 1.8 0.5 10
@param line float "Contorno" 130 0 400
@param ink color "Tinta" #14121aff
@common
fn lua(p: vec2f) -> vec2f { let s = smp_clamp(p); return vec2f(luma(s.rgb), s.a); }
fn sob(p: vec2f, w: f32) -> f32 {
  let e = max(w, px);
  let a = lua(p + vec2f(-e, -e)); let b = lua(p + vec2f(0.0, -e)); let c = lua(p + vec2f(e, -e));
  let d = lua(p + vec2f(-e, 0.0)); let f = lua(p + vec2f(e, 0.0));
  let g = lua(p + vec2f(-e, e)); let h = lua(p + vec2f(0.0, e)); let i = lua(p + vec2f(e, e));
  let x = c + 2.0 * f + i - a - 2.0 * d - g; let y = g + 2.0 * h + i - a - 2.0 * b - c;
  let m = sqrt(x * x + y * y) * 0.5;
  return max(m.x, m.y);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let s = smp(p); if (s.a < 0.002) { return vec4f(0.0); }
  // Ligero suavizado previo para obtener manchas limpias.
  var b = s;
  for (var k = 0; k < 8; k = k + 1) { b = b + smp_clamp(p + rot(vec2f(thick * (1.0 + f32(k % 2)), 0.0), f32(k) * 0.785)); }
  let u = unp(b); let l = luma(u); let n = max(floor(lev + 0.5), 2.0);
  let h = l * n - 0.5; let q = (floor(h) + smoothstep(0.42, 0.58, fract(h)) + 0.5) / n;
  var col = u * (q / max(l, 0.04));
  col = clamp(mix(vec3f(luma(col)), col, sat * 0.01), vec3f(0.0), vec3f(1.0));
  let c = max(cell, px * 2.0); let g = rot(p, 0.785) / c;
  let r = sqrt(clamp(0.72 - l, 0.0, 1.0)) * 0.6;
  let d = clamp((r - length(fract(g) - 0.5)) * c / px + 0.5, 0.0, 1.0) * step(0.03, r);
  col = col * (1.0 - d * dots * 0.007);
  let e = smoothstep(0.22, 0.6, sob(p, thick) * line * 0.01) * ink.a;
  return pre(mix(col, ink.rgb, e), s.a);
}
@end

@effect emboss "Relieve" stylize
@param ang angle "Ángulo de luz" 225
@param hgt float "Altura" 2.5 0.5 30
@param amt float "Intensidad" 130 0 500
@param kind enum "Base" 0 Gris|Imagen original
@pass
fn fx(p: vec2f) -> vec4f {
  let s = smp(p); let d = rot(vec2f(1.0, 0.0), radians(ang)) * hgt;
  let a = smp_clamp(p + d); let b = smp_clamp(p - d);
  let a2 = smp_clamp(p + d * 0.5); let b2 = smp_clamp(p - d * 0.5);
  let k = (luma(b.rgb + b2.rgb - a.rgb - a2.rgb) * 0.5 + (b.a - a.a) * 0.25) * amt * 0.01;
  let base = select(vec3f(0.5), unp(s), kind > 0.5);
  return pre(clamp(base + k, vec3f(0.0), vec3f(1.0)), s.a);
}
@end

@effect oil "Pintura al óleo" stylize
@param radius float "Tamaño de pincel" 9 1 40
@param hard float "Definición" 85 0 100
@param sat float "Saturación (%)" 115 0 300
@param relief float "Relieve" 12 0 100
@pass
fn fx(p: vec2f) -> vec4f {
  let src = smp(p); if (src.a < 0.002) { return vec4f(0.0); }
  var o = vec4f(0.0); var w = 0.0;
  var lo = vec4f(0.0); var hi = vec4f(0.0);
  // Cuatro sectores: pesa más el de menor varianza, que conserva los bordes.
  for (var q = 0; q < 4; q = q + 1) {
    let sg = vec2f(select(-1.0, 1.0, (q & 1) == 1), select(-1.0, 1.0, q > 1));
    var m = vec4f(0.0); var v = 0.0;
    for (var j = 0; j < 16; j = j + 1) {
      let c = smp_clamp(p + sg * vec2f(f32(j % 4), f32(j / 4)) * radius / 3.0);
      m = m + c; v = v + dot(c.rgb, c.rgb);
    }
    m = m / 16.0;
    let k = pow(0.003 + max(v / 16.0 - dot(m.rgb, m.rgb), 0.0), -(1.0 + hard * 0.05));
    o = o + m * k; w = w + k;
    if (q == 0) { lo = m; } else if (q == 3) { hi = m; }
  }
  o = o / w;
  let bump = luma(hi.rgb - lo.rgb) * relief * 0.02;
  let u = unp(o); let g = luma(u);
  return pre(clamp(mix(vec3f(g), u, sat * 0.01) - bump, vec3f(0.0), vec3f(1.0)), min(o.a, src.a));
}
@end

@effect thermal "Cámara térmica" stylize
@param amt float "Mezcla (%)" 100 0 100
@param gain float "Contraste" 115 10 400
@param shift float "Temperatura" 0 -100 100
@param kind enum "Paleta" 0 Arcoíris|Hierro|Hielo
@common
fn ramp(x: f32, a: vec3f, b: vec3f, c: vec3f, d: vec3f, e: vec3f) -> vec3f {
  let t = clamp(x, 0.0, 1.0) * 4.0;
  var o = mix(a, b, clamp(t, 0.0, 1.0));
  o = mix(o, c, clamp(t - 1.0, 0.0, 1.0));
  o = mix(o, d, clamp(t - 2.0, 0.0, 1.0));
  return mix(o, e, clamp(t - 3.0, 0.0, 1.0));
}
@pass
fn fx(p: vec2f) -> vec4f {
  let s = smp(p);
  let l = (luma(unp(s)) - 0.5) * gain * 0.01 + 0.5 + shift * 0.01;
  var c = ramp(l, vec3f(0.05, 0.03, 0.32), vec3f(0.08, 0.45, 0.85), vec3f(0.15, 0.8, 0.35), vec3f(0.98, 0.78, 0.12), vec3f(0.95, 0.15, 0.1));
  if (kind > 1.5) { c = ramp(l, vec3f(0.02, 0.03, 0.1), vec3f(0.06, 0.2, 0.45), vec3f(0.15, 0.5, 0.8), vec3f(0.55, 0.85, 0.95), vec3f(1.0)); }
  else if (kind > 0.5) { c = ramp(l, vec3f(0.02, 0.01, 0.08), vec3f(0.4, 0.05, 0.5), vec3f(0.88, 0.25, 0.2), vec3f(1.0, 0.68, 0.1), vec3f(1.0, 0.98, 0.85)); }
  return mix(s, pre(c, s.a), amt * 0.01);
}
@end

@effect night "Visión nocturna" stylize
@param gain float "Amplificación (%)" 100 0 500
@param grain float "Ruido" 35 0 100
@param lines float "Líneas" 25 0 100
@param vig float "Viñeta" 65 0 100
@param tint color "Fósforo" #5cff6aff
@timed
@pass
fn fx(p: vec2f) -> vec4f {
  let s = smp(p); let k = floor(time * 24.0);
  let g = floor(p / 2.0) + fract(vec2f(k * 0.7548, k * 0.5698)) * 311.0 + fract(seed * 0.618034) * 37.0;
  var l = luma(unp(s)) * gain * 0.01;
  // Curva de tubo intensificador: levanta sombras y comprime luces.
  l = 1.0 - exp(-l * 1.6);
  l = l + (hash21(g) + hash21(g + 71.3) - 1.0) * grain * 0.0045;
  l = l * (1.0 - lines * 0.005 * (1.0 + cos(TAU * p.y / max(4.0, px * 3.0))));
  let v = length(p / max(hs, vec2f(1.0)));
  l = clamp(l * (1.0 - vig * 0.01 * smoothstep(0.55, 1.25, v)), 0.0, 1.0);
  return pre(mix(tint.rgb * l, vec3f(l), pow(l, 4.0) * 0.6) * tint.a + unp(s) * (1.0 - tint.a), s.a);
}
@end

@effect chromatic "Aberración cromática" stylize
@param amt float "Intensidad" 14 -150 150
@param center point "Centro" 0 0
@param fall float "Crecimiento hacia el borde" 1.6 0 4
@pad amt*1
@pass
fn fx(p: vec2f) -> vec4f {
  let v = p - center; let r = length(v) / max(length(hs), 1.0);
  let d = v / max(length(v), 1e-3) * pow(max(r, 1e-4), fall) * amt;
  var c = vec3f(0.0); var a = vec3f(0.0); var w = vec3f(0.0);
  let j = hash21(p / px) - 0.5;
  // Integra el espectro: cada muestra aporta según su longitud de onda.
  for (var i = 0; i < 16; i = i + 1) {
    let t = (f32(i) + 0.5 + j * 0.8) / 16.0 * 2.0 - 1.0;
    let k = max(vec3f(1.0) - abs(vec3f(t + 0.75, t, t - 0.75)) * 1.5, vec3f(0.0));
    let s = smp(p + d * t);
    c = c + s.rgb * k; a = a + s.a * k; w = w + k;
  }
  c = c / w; a = a / w;
  return vec4f(c, max(a.r, max(a.g, a.b)));
}
@end

@effect rgb_split "Separación RGB" stylize
@param dist float "Distancia" 12 -300 300
@param ang angle "Ángulo" 0
@param kind enum "Canales" 0 Rojo / azul|Rojo / cian|Verde / magenta|Azul / amarillo
@param opa float "Mezcla (%)" 100 0 100
@pad dist*1
@pass
fn fx(p: vec2f) -> vec4f {
  let d = rot(vec2f(1.0, 0.0), radians(ang)) * dist;
  let a = smp(p - d); let b = smp(p); let c = smp(p + d);
  var o = vec3f(a.r, b.g, c.b); var al = max(a.a, max(b.a, c.a));
  if (kind > 0.5) {
    al = max(a.a, c.a);
    o = vec3f(a.r, c.g, c.b);
    if (kind > 2.5) { o = vec3f(c.r, c.g, a.b); } else if (kind > 1.5) { o = vec3f(c.r, a.g, c.b); }
  }
  return mix(b, vec4f(o, al), opa * 0.01);
}
@end

@effect glitch "Glitch digital" stylize
@param amt float "Intensidad" 50 0 100
@param blk float "Tamaño de banda" 48 4 400
@param split float "Separación de color" 10 0 100
@param speed float "Cambios por segundo" 10 0 60
@param corrupt float "Bloques dañados" 35 0 100
@pad amt*1.2 + split*1.5
@timed
@pass
fn fx(p: vec2f) -> vec4f {
  let k = floor(time * speed); let sd = fract(seed * 0.618034) * 91.0;
  let t = fract(vec2f(k * 0.7548, k * 0.5698)) * 173.0 + sd;
  let burst = 0.45 + 0.55 * hash21(t);
  let b = max(blk, 2.0); let y = p.y + hs.y;
  // Dos escalas de bandas: saltos grandes y temblor fino.
  let i = floor(y / b + hash21(t + 3.0) * 7.0);
  let j = floor(y / (b * 0.22) + hash21(t + 9.0) * 5.0);
  let on = step(1.0 - amt * 0.006, hash21(vec2f(i, 1.7) + t));
  let fine = step(1.0 - amt * 0.003, hash21(vec2f(j, 8.3) + t));
  var x = (hash21(vec2f(i, 5.1) + t) - 0.5) * 2.0 * on + (hash21(vec2f(j, 2.9) + t) - 0.5) * 0.8 * fine;
  x = clamp(x, -1.0, 1.0) * amt * 1.2 * burst;
  let sp = split * (0.5 + burst * 0.5 + on * 0.5);
  let q = vec2f(p.x - x, p.y);
  let r = smp(q - vec2f(sp, 0.0)); let g = smp(q); let u = smp(q + vec2f(sp, 0.0));
  var c = vec4f(r.r, g.g, u.b, max(r.a, max(g.a, u.a)));
  let m = floor(vec2f((p.x + hs.x) / (b * 2.4), y / (b * 0.5)));
  let h = hash21(m + t + 21.0);
  let hit = step(1.0 - corrupt * 0.0016 * (0.4 + burst), h) * step(0.01, amt);
  if (hit > 0.5) {
    let e = smp(floor(q / (b * 0.25)) * b * 0.25);
    c = select(vec4f(e.a - e.rgb, e.a), vec4f(e.gbr, e.a), fract(h * 977.0) > 0.35);
  }
  return c;
}
@end

@effect vhs "Cinta VHS" stylize
@param amt float "Inestabilidad" 45 0 100
@param bleed float "Sangrado de color" 14 0 80
@param grain float "Ruido" 30 0 100
@param band float "Banda de seguimiento" 55 0 100
@param lines float "Líneas" 25 0 100
@param speed float "Velocidad" 1 0 5
@pad amt*0.5 + band*0.6
@timed
@pass
fn fx(p: vec2f) -> vec4f {
  let t = time * speed; let k = floor(t * 30.0); let sd = fract(seed * 0.618034) * 43.0;
  let f = fract(vec2f(k * 0.7548, k * 0.5698)) * 227.0 + sd;
  let ln = floor(p.y / 3.0);
  var x = (noise(vec2f(p.y * 0.012, t * 1.7 + sd)) - 0.5) * amt * 0.34;
  x = x + (hash21(vec2f(ln, 0.0) + f) - 0.5) * amt * 0.06;
  // Franja de mala lectura que recorre la imagen.
  let by = (fract(t * 0.16 + 0.35) * 1.4 - 0.7) * size.y;
  let e = (p.y - by) / max(size.y * 0.045, 1.0);
  let trk = exp(-e * e) * band * 0.01;
  x = x + trk * (noise(vec2f(ln * 0.5, t * 20.0)) - 0.35) * 70.0;
  let q = vec2f(p.x - x, p.y);
  let s = smp(q);
  // La luma se conserva nítida; el croma se promedia y llega retrasado.
  var b = vec4f(0.0); var w = 0.0;
  for (var i = 0; i < 9; i = i + 1) {
    let u = f32(i) / 8.0; let g = 1.0 - u * 0.75;
    b = b + smp(q + vec2f((0.25 - u * 1.25) * bleed, 0.0)) * g; w = w + g;
  }
  b = b / w;
  let soft = mix(s, smp(q + vec2f(1.5, 0.0)), 0.5);
  var c = vec3f(luma(soft.rgb)) + (b.rgb - vec3f(luma(b.rgb))) * 1.15;
  let n = hash21(floor(vec2f(p.x * 0.4, p.y * 0.7)) + f) - 0.5;
  c = c + n * grain * 0.0045 * s.a;
  c = c + step(1.0 - trk * 0.4, hash21(vec2f(floor(p.x / 9.0), ln) + f + 5.0)) * 0.7 * s.a;
  c = c * (1.0 - lines * 0.004 * (1.0 + cos(TAU * p.y / max(4.0, px * 3.0))));
  c = mix(c, vec3f(0.07, 0.06, 0.1) * s.a, 0.1);
  return vec4f(clamp(c, vec3f(0.0), vec3f(s.a)), s.a);
}
@end

@effect scanlines "Líneas de barrido" stylize
@param gap float "Separación" 6 1 100
@param dark float "Oscuridad" 45 0 100
@param ang angle "Ángulo" 0
@param phase angle "Fase" 0
@param mask float "Máscara RGB" 25 0 100
@param boost float "Compensar brillo" 25 0 100
@pass
fn fx(p: vec2f) -> vec4f {
  let s = smp(p); let q = rot(p, -radians(ang)); let g = max(gap, 0.5);
  // Se desvanece cuando la línea no cabe en la resolución de salida.
  let vis = clamp(g / px - 1.5, 0.0, 1.0);
  let l = 0.5 + 0.5 * cos(TAU * q.y / g + radians(phase));
  var c = s.rgb * (1.0 - dark * 0.01 * mix(0.5, 1.0 - l, vis));
  let m = vec3f(1.0) + cos(TAU * (q.x / (g * 1.5) - vec3f(0.0, 1.0, 2.0) / 3.0)) * mask * 0.006 * vis;
  c = c * m * (1.0 + boost * 0.01);
  return vec4f(clamp(c, vec3f(0.0), vec3f(s.a)), s.a);
}
@end

@effect grain "Grano de película" stylize
@param amt float "Intensidad" 35 0 150
@param sz float "Tamaño" 1.6 0.5 12
@param resp float "Más en sombras" 50 0 100
@param colr float "Color" 20 0 100
@param fps float "Cuadros por segundo" 24 0 60
@timed
@common
fn gr(q: vec2f) -> f32 { return noise(q) + noise(q * 1.7 + 33.3) + hash21(floor(q * 1.3)) - 1.5; }
@pass
fn fx(p: vec2f) -> vec4f {
  let s = smp(p); let k = floor(time * fps);
  let q = p / max(sz, px) + fract(vec2f(k * 0.7548, k * 0.5698)) * 397.0 + fract(seed * 0.618034) * 61.0;
  let u = unp(s); let l = clamp(luma(u), 0.0, 1.0);
  let m = gr(q);
  let n = mix(vec3f(m), vec3f(m, gr(q + 101.7), gr(q + 211.9)), colr * 0.01);
  let a = mix(1.0, 1.5 * (1.0 - l) * (0.35 + l) * 1.6, resp * 0.01);
  return pre(clamp(u + n * amt * 0.0035 * a, vec3f(0.0), vec3f(1.0)), s.a);
}
@end

@effect static_noise "Ruido estático" stylize
@param amt float "Intensidad" 45 0 100
@param sz float "Tamaño" 3 1 40
@param roll float "Barras" 40 0 100
@param colr float "Color" 0 0 100
@param fps float "Cuadros por segundo" 20 0 60
@timed
@pass
fn fx(p: vec2f) -> vec4f {
  let s = smp(p); let k = floor(time * fps); let g = max(sz, px);
  let i = floor(vec2f(p.x / (g * 1.6), p.y / g)) + fract(vec2f(k * 0.7548, k * 0.5698)) * 397.0 + fract(seed * 0.618034) * 29.0;
  let a = hash21(i);
  let n = mix(vec3f(a), vec3f(a, hash21(i + 57.1), hash21(i + 93.7)), colr * 0.01);
  let b = noise(vec2f(p.y / max(size.y, 1.0) * 5.0 - time * 1.3, 4.0));
  let m = clamp(amt * 0.01 * (1.0 + (b - 0.5) * 2.4 * roll * 0.01), 0.0, 1.0);
  return pre(mix(unp(s), n * n, m), s.a);
}
@end

@effect vignette "Viñeta" stylize
@param amt float "Intensidad" 70 0 100
@param radius float "Radio (%)" 60 0 200
@param soft float "Suavidad (%)" 75 1 200
@param oval float "Redondez" 0 0 100
@param center point "Centro" 0 0
@param tint color "Color" #000000ff
@pass
fn fx(p: vec2f) -> vec4f {
  let s = smp(p);
  let e = mix(hs, vec2f(min(hs.x, hs.y)), oval * 0.01);
  let d = length((p - center) / max(e, vec2f(1.0)));
  let k = smoothstep(radius * 0.01, (radius + max(soft, 1.0)) * 0.01, d) * amt * 0.01 * tint.a;
  return vec4f(mix(s.rgb, tint.rgb * s.a, k), s.a);
}
@end
