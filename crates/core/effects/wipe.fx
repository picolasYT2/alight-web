# Transiciones: `prog` va de 0 (oculto) a 100 (visible por completo).
# `rev(d, s)` da la visibilidad de un punto cuyo turno de aparición es d (0..1)
# con una franja de suavizado s; es exactamente 0 y 1 en los extremos.

@effect wipe_linear "Barrido lineal" wipe
@param prog float "Progreso" 50 0 100
@param ang angle "Dirección" 0
@param soft float "Suavidad" 12 0 100
@common
fn rev(d: f32, s: f32) -> f32 {
  let w = max(s, 1e-4);
  return clamp((prog * 0.01 * (1.0 + w) - clamp(d, 0.0, 1.0)) / w, 0.0, 1.0);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let n = rot(vec2f(1.0, 0.0), radians(ang));
  let e = max(abs(n.x) * size.x + abs(n.y) * size.y, 1.0);
  return smp(p) * rev(dot(p, n) / e + 0.5, max(soft * 0.01, px / e));
}
@end

@effect wipe_clock "Barrido de reloj" wipe
@param prog float "Progreso" 50 0 100
@param ang angle "Ángulo inicial" 0
@param center point "Centro" 0 0
@param kind enum "Sentido" 0 Horario|Antihorario|Ambos
@param arms float "Aspas" 1 1 24
@param soft float "Suavidad" 3 0 100
@common
fn rev(d: f32, s: f32) -> f32 {
  let w = max(s, 1e-4);
  return clamp((prog * 0.01 * (1.0 + w) - clamp(d, 0.0, 1.0)) / w, 0.0, 1.0);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let v = rot(p - center, -radians(ang)); let n = max(floor(arms + 0.5), 1.0);
  var a = fract(atan2(v.x, -v.y + select(0.0, 1e-5, abs(v.y) < 1e-5)) / TAU * n);
  if (kind > 1.5) { a = 1.0 - abs(a * 2.0 - 1.0); } else if (kind > 0.5) { a = 1.0 - a; }
  return smp(p) * rev(a, max(soft * 0.01, min(px * n / (TAU * max(length(v), 0.1)), 1.0)));
}
@end

@effect wipe_iris "Iris" wipe
@param prog float "Progreso" 50 0 100
@param form enum "Forma" 0 Círculo|Rombo|Cuadrado|Estrella|Hexágono
@param center point "Centro" 0 0
@param turn angle "Giro" 0
@param soft float "Suavidad" 3 0 100
@param inv bool "Desde los bordes" 0
@common
fn rev(d: f32, s: f32) -> f32 {
  let w = max(s, 1e-4);
  return clamp((prog * 0.01 * (1.0 + w) - clamp(d, 0.0, 1.0)) / w, 0.0, 1.0);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let v = rot(p - center, -radians(turn)); let q = abs(v);
  let r = max(length(hs + abs(center)), 1.0);
  // Distancia según la forma; `m` es su máximo posible dentro de la capa.
  var d = length(v); var m = 1.0;
  if (form > 3.5) { d = max(q.x * 0.8660254 + q.y * 0.5, q.y); }
  else if (form > 2.5) {
    let a = atan2(v.x, -v.y + select(0.0, 1e-5, abs(v.y) < 1e-5)) / TAU * 5.0;
    let t = abs(fract(a + 0.5) - 0.5) * TAU / 5.0;
    // Recta entre punta (radio 1) y valle (radio 0,42) de la estrella.
    let k = vec2f(0.42 * 0.5877853, 1.0 - 0.42 * 0.809017);
    d = d * (cos(t) * k.x + sin(t) * k.y) / k.x; m = 2.4;
  }
  else if (form > 1.5) { d = max(q.x, q.y); }
  else if (form > 0.5) { d = q.x + q.y; m = 1.4143; }
  d = d / (r * m);
  if (inv > 0.5) { d = 1.0 - d; }
  return smp(p) * rev(d, max(soft * 0.01, px * 1.5 / r));
}
@end

@effect wipe_blinds "Persianas" wipe
@param prog float "Progreso" 50 0 100
@param wid float "Ancho de lama" 90 4 1000
@param ang angle "Ángulo" 90
@param casc float "Escalonado" 60 0 300
@param soft float "Suavidad" 4 0 100
@common
fn rev(d: f32, s: f32) -> f32 {
  let w = max(s, 1e-4);
  return clamp((prog * 0.01 * (1.0 + w) - clamp(d, 0.0, 1.0)) / w, 0.0, 1.0);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let n = rot(vec2f(1.0, 0.0), radians(ang)); let w = max(wid, 1.0);
  let e = max(abs(n.x) * size.x + abs(n.y) * size.y, 1.0);
  let x = dot(p, n) + e * 0.5; let c = casc * 0.01;
  let g = clamp((floor(x / w) + 0.5) * w / e, 0.0, 1.0);
  return smp(p) * rev((fract(x / w) + g * c) / (1.0 + c), max(soft * 0.01, px / w) / (1.0 + c));
}
@end

@effect wipe_checker "Tablero" wipe
@param prog float "Progreso" 50 0 100
@param cell float "Tamaño de casilla" 100 5 1000
@param order enum "Orden" 2 Ajedrez|Aleatorio|Diagonal|Desde el centro
@param kind enum "Aparición" 1 Fundido|Crecer
@param over_t float "Solapamiento" 50 5 200
@common
fn rev(d: f32, s: f32) -> f32 {
  let w = max(s, 1e-4);
  return clamp((prog * 0.01 * (1.0 + w) - clamp(d, 0.0, 1.0)) / w, 0.0, 1.0);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let c = max(cell, 1.0); let n = ceil(size / c);
  let i = floor((p + hs) / c);
  var d = 0.0;
  if (order > 2.5) { d = length((i + 0.5) * c - hs) / max(length(hs) + c, 1.0); }
  else if (order > 1.5) { d = (i.x + i.y) / max(n.x + n.y - 2.0, 1.0); }
  else if (order > 0.5) { d = hash21(i + fract(seed * 0.618034) * 37.0); }
  else { d = step(0.25, fract((i.x + i.y) * 0.5)); }
  let k = rev(d, over_t * 0.01);
  if (kind < 0.5) { return smp(p) * k; }
  let f = abs(fract((p + hs) / c) - 0.5);
  return smp(p) * clamp((k * (0.5 + px / c) - max(f.x, f.y)) * c / px, 0.0, 1.0);
}
@end

@effect wipe_noise "Disolver con ruido" wipe
@param prog float "Progreso" 50 0 100
@param scl float "Tamaño" 110 2 1000
@param soft float "Suavidad" 10 0 100
@param bias float "Dirección" 0 0 100
@param ang angle "Ángulo de dirección" 0
@common
fn rev(d: f32, s: f32) -> f32 {
  let w = max(s, 1e-4);
  return clamp((prog * 0.01 * (1.0 + w) - clamp(d, 0.0, 1.0)) / w, 0.0, 1.0);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let f = fbm(p / max(scl, 1.0) + fract(seed * 0.618034) * 79.0, 0.0);
  let n = rot(vec2f(1.0, 0.0), radians(ang));
  let g = clamp(dot(p, n) / max(abs(n.x) * size.x + abs(n.y) * size.y, 1.0) + 0.5, 0.0, 1.0);
  return smp(p) * rev(mix(clamp((f - 0.2) / 0.6, 0.0, 1.0), g * 0.8 + f * 0.2, bias * 0.01), max(soft * 0.01, 0.01));
}
@end

@effect wipe_burn "Quemado" wipe
@param prog float "Progreso" 50 0 100
@param scl float "Tamaño" 170 5 1000
@param wid float "Ancho de brasa" 9 0.5 50
@param hot color "Color de brasa" #ff8a1fff
@param char_c color "Color quemado" #1a0c06ff
@param bias float "Dirección" 30 0 100
@param ang angle "Ángulo de dirección" -90
@pass
fn fx(p: vec2f) -> vec4f {
  let s = smp(p);
  let f = fbm(p / max(scl, 1.0) + fract(seed * 0.618034) * 79.0, 0.0);
  let n = rot(vec2f(1.0, 0.0), radians(ang));
  let g = clamp(dot(p, n) / max(abs(n.x) * size.x + abs(n.y) * size.y, 1.0) + 0.5, 0.0, 1.0);
  let d = clamp(mix(clamp((f - 0.2) / 0.6, 0.0, 1.0), g * 0.65 + f * 0.35, bias * 0.01), 0.0, 1.0);
  // Avance local medido en anchos de brasa: hueco, brasa, tizne y capa intacta.
  let w = max(wid * 0.01, 0.003);
  let x = (prog * 0.01 * (1.0 + 3.0 * w) - d) / w;
  let a = clamp(x * 6.0, 0.0, 1.0);
  let soot = 1.0 - smoothstep(0.9, 3.0, x);
  let fire = smoothstep(1.3, 0.0, x);
  var c = mix(s.rgb, char_c.rgb * s.a, soot * char_c.a);
  c = mix(c, hot.rgb * s.a, smoothstep(0.1, 0.55, fire) * hot.a);
  c = mix(c, mix(hot.rgb, vec3f(1.0, 0.97, 0.8), 0.75) * s.a, smoothstep(0.65, 1.0, fire) * hot.a);
  return vec4f(c, s.a) * a;
}
@end

@effect wipe_slide "Deslizar franjas" wipe
@param prog float "Progreso" 50 0 100
@param count float "Franjas" 7 1 60
@param ang angle "Ángulo" 0
@param casc float "Escalonado" 150 0 300
@param alt enum "Sentido" 0 Alterno|Igual|Opuesto
@common
fn rev(d: f32, s: f32) -> f32 {
  let w = max(s, 1e-4);
  return clamp((prog * 0.01 * (1.0 + w) - clamp(d, 0.0, 1.0)) / w, 0.0, 1.0);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let t = rot(vec2f(1.0, 0.0), radians(ang)); let n = vec2f(-t.y, t.x);
  let e = max(abs(n.x) * size.x + abs(n.y) * size.y, 1.0);
  let m = max(floor(count + 0.5), 1.0);
  let i = clamp(floor((dot(p, n) / e + 0.5) * m), 0.0, m - 1.0);
  let k = rev(i / max(m - 1.0, 1.0) * casc * 0.01 / (1.0 + casc * 0.01), 1.0 / (1.0 + casc * 0.01));
  if (k <= 0.0) { return vec4f(0.0); }
  var s = 1.0;
  if (alt > 1.5) { s = -1.0; } else if (alt < 0.5) { s = select(-1.0, 1.0, fract(i * 0.5) > 0.25); }
  let u = 1.0 - k;
  let l = abs(t.x) * U.src.z + abs(t.y) * U.src.w;
  return smp(p + t * s * u * u * l);
}
@end

@effect wipe_dots "Puntos crecientes" wipe
@param prog float "Progreso" 50 0 100
@param cell float "Separación" 44 4 400
@param ang angle "Dirección" 30
@param spread float "Escalonado" 120 0 400
@param radial bool "Desde el centro" 0
@common
fn rev(d: f32, s: f32) -> f32 {
  let w = max(s, 1e-4);
  return clamp((prog * 0.01 * (1.0 + w) - clamp(d, 0.0, 1.0)) / w, 0.0, 1.0);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let c = max(cell, 2.0); let n = rot(vec2f(1.0, 0.0), radians(ang));
  let e = max(abs(n.x) * size.x + abs(n.y) * size.y, 1.0);
  let q = p / c; let i = floor(q); let h = spread * 0.01;
  var m = 0.0;
  for (var k = 0; k < 9; k = k + 1) {
    let g = i + vec2f(f32(k % 3) - 0.5, f32(k / 3) - 0.5);
    var d = dot(g * c, n) / e + 0.5;
    if (radial > 0.5) { d = length(g * c) / max(length(hs), 1.0); }
    let r = rev(clamp(d, 0.0, 1.0) * h / (1.0 + h), 1.0 / (1.0 + h));
    m = max(m, clamp((r * (0.7072 + px / c) - distance(q, g)) * c / px, 0.0, 1.0));
  }
  return smp(p) * m;
}
@end

@effect wipe_pixels "Disolver en píxeles" wipe
@param prog float "Progreso" 50 0 100
@param cell float "Píxel máximo" 64 2 400
@param soft float "Solapamiento" 35 1 100
@common
fn rev(d: f32, s: f32) -> f32 {
  let w = max(s, 1e-4);
  return clamp((prog * 0.01 * (1.0 + w) - clamp(d, 0.0, 1.0)) / w, 0.0, 1.0);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let t = clamp(prog * 0.01, 0.0, 1.0);
  // El bloque se divide por la mitad en cada escalón hasta el detalle completo.
  let c = max(cell, 1.0) * exp2(-floor(t * 5.999));
  let g = max(cell * 0.25, px);
  let k = rev(hash21(floor((p + hs) / g) + fract(seed * 0.618034) * 31.0), soft * 0.01);
  if (k <= 0.0) { return vec4f(0.0); }
  if (c <= px * 1.5 || t >= 1.0) { return smp(p) * k; }
  let o = floor((p + hs) / c) * c - hs;
  var s = vec4f(0.0);
  for (var j = 0; j < 9; j = j + 1) { s = s + smp(o + (vec2f(f32(j % 3), f32(j / 3)) + 0.5) * c / 3.0); }
  return s / 9.0 * k;
}
@end

@effect wipe_curtain "Cortina doble" wipe
@param prog float "Progreso" 50 0 100
@param ang angle "Ángulo" 0
@param kind enum "Modo" 0 Abrir desde el centro|Cerrar desde los bordes|Deslizar mitades
@param soft float "Suavidad" 2 0 100
@common
fn rev(d: f32, s: f32) -> f32 {
  let w = max(s, 1e-4);
  return clamp((prog * 0.01 * (1.0 + w) - clamp(d, 0.0, 1.0)) / w, 0.0, 1.0);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let n = rot(vec2f(1.0, 0.0), radians(ang));
  let e = max(abs(n.x) * size.x + abs(n.y) * size.y, 1.0) * 0.5;
  let x = dot(p, n); var d = min(abs(x) / e, 1.0);
  if (kind > 1.5) {
    let u = 1.0 - clamp(prog * 0.01, 0.0, 1.0); let l = e + max(U.src.z - size.x, U.src.w - size.y) * 0.5;
    let g = select(-1.0, 1.0, x > 0.0); let q = x - g * u * l;
    // Cada mitad solo muestra su propio lado de la imagen.
    return smp(p - n * g * u * l) * clamp(q * g / px + 0.5 + step(u, 0.0), 0.0, 1.0) * step(u, 0.9999);
  }
  if (kind > 0.5) { d = 1.0 - d; }
  return smp(p) * rev(d, max(soft * 0.01, px / e));
}
@end

@effect wipe_spiral "Espiral" wipe
@param prog float "Progreso" 50 0 100
@param turns float "Vueltas" 5 1 30
@param ang angle "Ángulo inicial" 0
@param center point "Centro" 0 0
@param soft float "Suavidad" 3 0 100
@param inv bool "Desde fuera" 0
@common
fn rev(d: f32, s: f32) -> f32 {
  let w = max(s, 1e-4);
  return clamp((prog * 0.01 * (1.0 + w) - clamp(d, 0.0, 1.0)) / w, 0.0, 1.0);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let v = rot(p - center, -radians(ang)); let n = max(turns, 1.0);
  let r = max(length(hs + abs(center)), 1.0);
  let a = atan2(v.x, -v.y + select(0.0, 1e-5, abs(v.y) < 1e-5)) / TAU + 0.5;
  // Posición a lo largo del brazo de la espiral, de dentro afuera.
  let s = length(v) / r * n;
  var d = (floor(s - a) + a + 1.0) / (n + 1.0);
  if (inv > 0.5) { d = 1.0 - d; }
  return smp(p) * rev(d, max(soft * 0.01, 0.002));
}
@end

@effect wipe_melt "Derretir" wipe
@param prog float "Progreso" 50 0 100
@param wid float "Ancho de gota" 26 2 300
@param rough float "Irregularidad" 110 0 200
@param ang angle "Dirección" 90
@common
fn rev(d: f32, s: f32) -> f32 {
  let w = max(s, 1e-4);
  return clamp((prog * 0.01 * (1.0 + w) - clamp(d, 0.0, 1.0)) / w, 0.0, 1.0);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let t = rot(vec2f(1.0, 0.0), radians(ang)); let w = max(wid, 1.0);
  let x = dot(p, vec2f(-t.y, t.x)) / w + fract(seed * 0.618034) * 41.0;
  let h = clamp((noise(vec2f(x, 2.0)) * 0.6 + noise(vec2f(x * 0.23, 9.0)) * 0.4 - 0.12) / 0.76, 0.0, 1.0);
  let c = rough * 0.01;
  let k = rev(h * c / (1.0 + c), 1.0 / (1.0 + c));
  if (k <= 0.0) { return vec4f(0.0); }
  let u = 1.0 - k;
  let l = abs(t.x) * U.src.z + abs(t.y) * U.src.w;
  let along = dot(p, t) + (abs(t.x) * size.x + abs(t.y) * size.y) * 0.5;
  // La columna cae y se alarga; lo que sale del contenido queda recortado.
  let y = along - u * l;
  if (y < 0.0 && u > 0.0) { return vec4f(0.0); }
  return smp(p - t * (along - y * (1.0 - 0.35 * u)));
}
@end

@effect wipe_flip "Mosaicos giratorios" wipe
@param prog float "Progreso" 50 0 100
@param cell float "Tamaño de mosaico" 120 8 1000
@param casc float "Escalonado" 160 0 400
@param ang angle "Dirección" 30
@param axis enum "Eje" 0 Vertical|Horizontal
@param shade float "Sombreado" 50 0 100
@common
fn rev(d: f32, s: f32) -> f32 {
  let w = max(s, 1e-4);
  return clamp((prog * 0.01 * (1.0 + w) - clamp(d, 0.0, 1.0)) / w, 0.0, 1.0);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let c = max(cell, 2.0); let m = (floor(p / c) + 0.5) * c;
  let n = rot(vec2f(1.0, 0.0), radians(ang)); let h = casc * 0.01;
  let e = max(abs(n.x) * size.x + abs(n.y) * size.y, 1.0);
  let k = rev(clamp(dot(m, n) / e + 0.5, 0.0, 1.0) * h / (1.0 + h), 1.0 / (1.0 + h));
  if (k <= 0.001) { return vec4f(0.0); }
  if (k >= 1.0) { return smp(p); }
  let a = (1.0 - k) * PI * 0.5;
  var d = (p - m) / c; if (axis > 0.5) { d = d.yx; }
  // Giro del mosaico sobre su eje con perspectiva suave.
  let x = d.x / max(cos(a) - d.x * sin(a) * 0.45, 1e-3);
  let y = d.y * (1.0 + x * sin(a) * 0.45);
  let g = (0.5 - max(abs(x), abs(y))) * c / px + 0.5;
  var q = vec2f(x, y); if (axis > 0.5) { q = q.yx; }
  let s = smp(m + q * c) * clamp(g, 0.0, 1.0);
  return vec4f(s.rgb * (1.0 - shade * 0.01 * sin(a) * (0.7 + x)), s.a);
}
@end
