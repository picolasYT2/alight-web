# Repetir: copias y mosaicos. Las medidas de ampliación están en píxeles para
# que el margen de la salida sea exacto.
# `cpy(q, z)` muestrea una copia reducida: z = píxeles de origen por píxel local.

@effect tile "Mosaico de movimiento" repeat
@param extx float "Ampliar ancho (px)" 250 0 2000
@param exty float "Ampliar alto (px)" 250 0 2000
@param zoom float "Tamaño del mosaico (%)" 60 2 400
@param shift point "Desplazamiento" 0 0
@param ang angle "Giro" 0
@param mirr bool "Bordes en espejo" 1
@param row float "Desfase de filas (%)" 0 -100 100
@pad extx*1 + exty*1
@pass
fn fx(p: vec2f) -> vec4f {
  let e = (hs + vec2f(extx, exty) - abs(p)) / px + 0.5;
  let k = clamp(min(e.x, e.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  let z = max(zoom * 0.01, 0.01);
  var c = vec4f(0.0);
  for (var i = 0; i < 4; i = i + 1) {
    let j = rot(vec2f(0.35, 0.0), f32(i) * PI * 0.5 + 0.46) * px;
    var q = rot(p + j - shift, -radians(ang)) / z;
    q.x = q.x + row * 0.01 * size.x * floor((q.y + hs.y) / max(size.y, 1.0));
    if (mirr > 0.5) { c = c + smp_mirror(q); } else { c = c + smp_tile(q); }
  }
  return c * 0.25 * k;
}
@end

@effect grid "Cuadrícula de copias" repeat
@param cols float "Columnas" 3 1 20
@param rows float "Filas" 3 1 20
@param gap float "Separación (%)" 6 0 90
@param fit enum "Ajuste" 0 Ajustar|Llenar|Estirar
@param alt enum "Alternar" 0 Nada|Reflejar columnas|Reflejar filas|Reflejar ambas
@param fade float "Variación de opacidad" 0 0 100
@pass
fn fx(p: vec2f) -> vec4f {
  let n = max(floor(vec2f(cols, rows) + 0.5), vec2f(1.0));
  let c = max(size / n, vec2f(1.0));
  let i = floor((p + hs) / c);
  if (i.x < 0.0 || i.y < 0.0 || i.x >= n.x || i.y >= n.y) { return vec4f(0.0); }
  let o = p + hs - (i + 0.5) * c; let g = max(1.0 - gap * 0.01, 0.01);
  let box_h = c * 0.5 - min(c.x, c.y) * gap * 0.005;
  var s = vec2f(min(1.0 / n.x, 1.0 / n.y) * g);
  if (fit > 1.5) { s = 2.0 * box_h / max(size, vec2f(1.0)); }
  else if (fit > 0.5) { s = vec2f(max(box_h.x / max(hs.x, 1.0), box_h.y / max(hs.y, 1.0))); }
  s = max(s, vec2f(1e-3));
  let e = (box_h - abs(o)) / px + 0.5; let k = clamp(min(e.x, e.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  var f = vec2f(1.0);
  if ((alt > 0.5 && alt < 1.5) || alt > 2.5) { f.x = 1.0 - 2.0 * step(0.25, fract(i.x * 0.5)); }
  if (alt > 1.5) { f.y = 1.0 - 2.0 * step(0.25, fract(i.y * 0.5)); }
  var a = vec4f(0.0);
  for (var j = 0; j < 16; j = j + 1) {
    let d = (vec2f(f32(j % 4), f32(j / 4)) - 1.5) * 0.25 * px;
    a = a + smp((o + d) / s * f);
  }
  return a / 16.0 * k * (1.0 - fade * 0.01 * hash21(i + fract(seed * 0.618034) * 53.0));
}
@end

@effect copies_line "Copias en línea" repeat
@param count float "Copias" 4 0 12
@param off point "Separación" 60 36
@param turn angle "Giro por copia" 0
@param zoom float "Escala por copia (%)" 92 10 150
@param fade float "Atenuación por copia (%)" 22 0 100
@param hue angle "Cambio de tono por copia" 0
@param order enum "Orden" 0 Copias detrás|Copias delante
@pad off*12
@pass
fn fx(p: vec2f) -> vec4f {
  var acc = vec4f(0.0); var q = p; var o = 1.0; var w = px;
  let z = max(zoom * 0.01, 0.05); let t = -radians(turn);
  for (var i = 0; i < 13; i = i + 1) {
    // Los recuentos fraccionarios hacen aparecer la última copia poco a poco.
    let k = clamp(count - f32(i) + 1.0, 0.0, 1.0);
    if (k <= 0.0) { break; }
    var s = (smp(q) + smp(q + vec2f(0.3, 0.3) * w)) * 0.5 * o * k;
    if (abs(hue) > 0.1 && i > 0 && s.a > 0.001) {
      let h = rgb2hsv(unp(s));
      s = pre(hsv2rgb(vec3f(fract(h.x + hue * f32(i) / 360.0), h.y, h.z)), s.a);
    }
    if (order > 0.5) { acc = over(s, acc); } else { acc = over(acc, s); }
    q = rot(q - off, t) / z; w = w / z; o = o * (1.0 - fade * 0.01);
  }
  return acc;
}
@end

@effect copies_ring "Copias en círculo" repeat
@param count float "Copias" 8 1 24
@param rad float "Radio (px)" 260 0 2000
@param zoom float "Escala (%)" 32 1 100
@param arc angle "Arco" 360
@param turn angle "Giro" 0
@param spin angle "Giro de cada copia" 0
@param face bool "Orientar al centro" 1
@param fade float "Atenuar a lo largo (%)" 0 0 100
@pad rad*1
@common
fn cpy(q: vec2f, z: f32) -> vec4f {
  let d = vec2f(0.36, 0.14) * px * z; let e = vec2f(-d.y, d.x);
  return (smp(q + d) + smp(q - d) + smp(q + e) + smp(q - e)) * 0.25;
}
@pass
fn fx(p: vec2f) -> vec4f {
  var acc = vec4f(0.0);
  let n = max(floor(count + 0.5), 1.0); let z = max(zoom * 0.01, 0.01);
  // Un arco completo no repite el extremo.
  let m = select(max(n - 1.0, 1.0), n, abs(abs(arc) - 360.0) < 0.01);
  for (var i = 0; i < 24; i = i + 1) {
    let f = f32(i); if (f >= n) { break; }
    let a = radians(turn + arc * f / m);
    let v = p - vec2f(sin(a), -cos(a)) * rad;
    if (dot(v, v) > dot(hs, hs) * z * z * 1.6 + 4.0) { continue; }
    let g = radians(spin) + a * step(0.5, face);
    acc = over(acc, cpy(rot(v, -g) / z, 1.0 / z) * (1.0 - fade * 0.01 * f / n));
  }
  return acc;
}
@end

@effect copies_zoom "Eco de escala" repeat
@param count float "Copias" 6 1 20
@param ext float "Expansión (px)" 180 0 1500
@param turn angle "Giro total" 0
@param center point "Centro" 0 0
@param fade float "Atenuación" 65 0 100
@param order enum "Orden" 0 Copias detrás|Copias delante
@pad ext*1
@pass
fn fx(p: vec2f) -> vec4f {
  let n = max(floor(count + 0.5), 1.0); var acc = smp(p);
  for (var i = 1; i <= 20; i = i + 1) {
    let f = f32(i) / n; if (f > 1.001) { break; }
    let z = 1.0 + f * ext / max(max(hs.x, hs.y), 1.0);
    let o = pow(1.0 - f * 0.9, fade * 0.04) * mix(1.0, 0.6, fade * 0.01);
    let s = smp(center + rot(p - center, -radians(turn) * f) / z) * o;
    if (order > 0.5) { acc = over(s, acc); } else { acc = over(acc, s); }
  }
  return acc;
}
@end

@effect copies_strew "Copias dispersas" repeat
@param count float "Copias" 14 1 24
@param rngx float "Dispersión horizontal (px)" 320 0 2000
@param rngy float "Dispersión vertical (px)" 320 0 2000
@param zmin float "Escala mínima (%)" 12 1 100
@param zmax float "Escala máxima (%)" 34 1 100
@param turn angle "Giro aleatorio" 60
@param drift float "Flotación (px)" 14 0 300
@param speed float "Velocidad" 0.4 0 10
@param keep bool "Mostrar original" 0
@pad rngx*1 + rngy*1 + drift*1
@timed
@common
fn cpy(q: vec2f, z: f32) -> vec4f {
  let d = vec2f(0.36, 0.14) * px * z; let e = vec2f(-d.y, d.x);
  return (smp(q + d) + smp(q - d) + smp(q + e) + smp(q - e)) * 0.25;
}
@pass
fn fx(p: vec2f) -> vec4f {
  var acc = vec4f(0.0); let n = floor(count + 0.5);
  if (keep > 0.5) { acc = smp(p); }
  let sd = fract(seed * 0.618034) * 67.0;
  for (var i = 0; i < 24; i = i + 1) {
    let f = f32(i); if (f >= n) { break; }
    let r = hash22(vec2f(f * 3.17, sd)); let h = hash22(vec2f(sd + 9.0, f * 5.31));
    let z = mix(zmin, zmax, h.x) * 0.01;
    let w = vec2f(sin(time * speed * (1.0 + h.y) + r.x * TAU), cos(time * speed * (1.3 + h.x) + r.y * TAU)) * drift;
    // Secuencia de Weyl con sacudida: reparte las copias sin amontonarlas.
    let u = fract(vec2f(f * 0.7548777, f * 0.5698403) + sd) * 0.8 + r * 0.2;
    let v = p - (u * 2.0 - 1.0) * vec2f(rngx, rngy) - w;
    if (dot(v, v) > dot(hs, hs) * z * z * 1.6 + 4.0) { continue; }
    let a = radians(turn) * (h.y * 2.0 - 1.0) * (1.0 + 0.2 * sin(time * speed + f));
    acc = over(acc, cpy(rot(v, -a) / max(z, 0.01), 1.0 / max(z, 0.01)));
  }
  return acc;
}
@end

@effect reflection "Reflejo de suelo" repeat
@param hgt float "Altura (px)" 240 1 2000
@param gap float "Separación (px)" 4 -500 500
@param opa float "Opacidad" 60 0 100
@param radius float "Desenfoque" 8 0 100
@param wave float "Ondulación (px)" 0 0 60
@param speed float "Velocidad de onda" 0.5 -5 5
@pad hgt*1 + gap*1
@timed
@pass
fn fx(p: vec2f) -> vec4f {
  let s = smp(p); let y = p.y - hs.y - gap;
  if (y < 0.0) { return s; }
  let t = y / max(hgt, 1.0); if (t >= 1.0) { return s; }
  let w = sin(y * 0.16 / (0.4 + t) - time * speed * TAU) * wave * (0.25 + t);
  let q = vec2f(p.x + w, hs.y - y);
  var c = vec4f(0.0); var k = 0.0;
  let j = hash21(p / px);
  for (var i = 0; i < 16; i = i + 1) {
    let a = (f32(i) + j) * 2.39996; let r = sqrt((f32(i) + 0.5) / 16.0);
    let g = 1.0 - 0.6 * r;
    c = c + smp(q + vec2f(cos(a), sin(a)) * r * radius * t) * g; k = k + g;
  }
  return over(s, c / k * opa * 0.01 * (1.0 - t) * (1.0 - t));
}
@end

@effect mirror_quad "Espejo cuádruple" repeat
@param quad enum "Cuadrante" 0 Superior izquierdo|Superior derecho|Inferior izquierdo|Inferior derecho
@param center point "Eje" 0 0
@param shift point "Desplazar imagen" 0 0
@param axes enum "Ejes" 0 Ambos|Solo horizontal|Solo vertical
@pass
fn fx(p: vec2f) -> vec4f {
  let e = (hs - abs(p)) / px + 0.5; let k = clamp(min(e.x, e.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  let v = p - center;
  var q = abs(v) * vec2f(select(-1.0, 1.0, (quad > 0.5 && quad < 1.5) || quad > 2.5), select(-1.0, 1.0, quad > 1.5));
  if (axes > 1.5) { q.x = v.x; } else if (axes > 0.5) { q.y = v.y; }
  return smp_mirror(center + q + shift) * k;
}
@end

@effect scroll "Desplazamiento infinito" repeat
@param speed float "Velocidad (px/s)" 140 -3000 3000
@param ang angle "Dirección" 0
@param zoom float "Escala (%)" 100 5 400
@param kind enum "Repetición" 0 Mosaico|Espejo
@param start float "Posición inicial (px)" 120 -2000 2000
@param blr float "Desenfoque de movimiento" 20 0 100
@timed
@pass
fn fx(p: vec2f) -> vec4f {
  let e = (hs - abs(p)) / px + 0.5; let k = clamp(min(e.x, e.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  let d = rot(vec2f(1.0, 0.0), radians(ang)); let z = max(zoom * 0.01, 0.01);
  // El obturador abarca como máximo un cuadro a 30 fps.
  let b = speed * blr * 0.01 / 30.0;
  var c = vec4f(0.0);
  for (var i = 0; i < 12; i = i + 1) {
    let t = (f32(i) + 0.5) / 12.0 - 0.5;
    let q = (p - d * (start + speed * time + b * t)) / z;
    if (kind > 0.5) { c = c + smp_mirror(q); } else { c = c + smp_tile(q); }
  }
  return c / 12.0 * k;
}
@end

@effect tunnel "Túnel infinito" repeat
@param ratio float "Escala entre copias (%)" 68 20 95
@param phase float "Avance" 0 -100 100
@param speed float "Velocidad" 0.3 -10 10
@param turn angle "Giro entre copias" 6
@param center point "Centro" 0 0
@param dark float "Oscurecer el fondo" 35 0 100
@timed
@pass
fn fx(p: vec2f) -> vec4f {
  let e = (hs - abs(p)) / px + 0.5; let k = clamp(min(e.x, e.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  let r = clamp(ratio * 0.01, 0.05, 0.97); let h = fract(phase + time * speed);
  var acc = vec4f(0.0);
  // De la copia más lejana (encima) a la más próxima. Los extremos se funden
  // para que el bucle no dé saltos.
  for (var i = 17; i >= -2; i = i - 1) {
    if (acc.a > 0.995) { break; }
    let g = f32(i) + 1.0 - h; let z = pow(r, g);
    var o = 1.0;
    if (i == 17) { o = h; } else if (i == -2) { o = 1.0 - h; }
    let q = center * (1.0 - z);
    var s = smp(rot(p - q, -radians(turn) * g) / z) * o;
    s = vec4f(s.rgb * (1.0 - dark * 0.01 * clamp(g / 9.0, 0.0, 1.0)), s.a);
    acc = over(acc, s);
  }
  return acc * k;
}
@end
