@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var lin: sampler;
struct VOut { @builtin(position) pos: vec4f, @location(0) uv: vec2f }
@vertex
fn vs(@builtin(vertex_index) i: u32) -> VOut {
  var o: VOut;
  let q = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
  o.pos = vec4f(q.x * 2.0 - 1.0, 1.0 - q.y * 2.0, 0.0, 1.0);
  o.uv = q;
  return o;
}
@fragment
fn fs(i: VOut) -> @location(0) vec4f { return textureSampleLevel(tex, lin, i.uv, 0.0); }
