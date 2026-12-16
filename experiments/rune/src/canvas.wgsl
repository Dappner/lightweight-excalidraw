// Rune's segment and triangle coverage routines from rune-render/shaders/shader.wgsl.
// Copyright (c) 2026 Anomaly, MIT. See ../RUNE-LICENSE.
fn segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, hw: f32, round: bool) -> f32 {
    let w = max(hw, 0.5);
    let weight = min(hw * 2.0, 1.0);
    let ab = b - a;
    let len = length(ab);
    let ap = p - a;
    var d: f32;
    if (len < 1e-4) {
        if (!round) {
            return 0.0;
        }
        d = length(ap) - w;
    } else {
        let dir = ab / len;
        let along = dot(ap, dir);
        if (round) {
            d = length(ap - dir * clamp(along, 0.0, len)) - w;
        } else {
            let across = abs(dir.x * ap.y - dir.y * ap.x);
            let q = vec2<f32>(abs(along - len * 0.5) - len * 0.5, across - w);
            d = min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0)));
        }
    }
    return clamp(0.5 - d, 0.0, 1.0) * weight;
}

// Signed distance from p to the edge a->b, positive on the side `c` lies on.
fn edge(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, c: vec2<f32>) -> f32 {
    let e = b - a;
    let l = max(length(e), 1e-6);
    let n = vec2<f32>(-e.y, e.x) / l;
    let s = select(-1.0, 1.0, dot(c - a, n) >= 0.0);
    return dot(p - a, n) * s;
}

// Whether p is on c's side of the edge a-b, decided so that the two triangles sharing the edge
// compute the same value with opposite signs and exactly one of them owns every pixel: the
// endpoints are put in a fixed order and ties go to the positive side.
fn owns(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, c: vec2<f32>) -> bool {
    let swap = a.x > b.x || (a.x == b.x && a.y > b.y);
    let lo = select(a, b, swap);
    let hi = select(b, a, swap);
    let e = hi - lo;
    let side = e.x * (c.y - lo.y) - e.y * (c.x - lo.x);
    let v = e.x * (p.y - lo.y) - e.y * (p.x - lo.x);
    if (side > 0.0) {
        return v >= 0.0;
    }
    return v < 0.0;
}

// Coverage across a polygon edge a->b. Only the edge itself is antialiased: past its ends
// (where a concave polygon's interior continues along the edge's line) the edge cuts hard, so
// the neighbouring triangle that owns those pixels is not shaded through.
fn soft(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, c: vec2<f32>) -> f32 {
    let d = edge(p, a, b, c);
    let e = b - a;
    let t = dot(p - a, e) / max(dot(e, e), 1e-6);
    if (t < 0.0 || t > 1.0) {
        return select(0.0, 1.0, d >= 0.0);
    }
    return clamp(d + 0.5, 0.0, 1.0);
}

// Coverage of a filled triangle; `aa` marks the polygon-boundary edges, which are antialiased
// (bits 0, 1, 2 for a->b, b->c, c->a). Other edges are shared with a neighbouring triangle and
// cut hard, with exactly one of the two owning each pixel.
fn triangle(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, c: vec2<f32>, aa: u32) -> f32 {
    var cov = 1.0;
    if ((aa & 1u) == 1u) {
        cov = cov * soft(p, a, b, c);
    } else if (!owns(p, a, b, c)) {
        return 0.0;
    }
    if ((aa & 2u) == 2u) {
        cov = cov * soft(p, b, c, a);
    } else if (!owns(p, b, c, a)) {
        return 0.0;
    }
    if ((aa & 4u) == 4u) {
        cov = cov * soft(p, c, a, b);
    } else if (!owns(p, c, a, b)) {
        return 0.0;
    }
    return cov;
}

// The instance buffer stays in the coordinates where Rune tessellated it.
struct Camera { transform: vec4f, viewport: vec4f }
@group(0) @binding(0) var<uniform> camera: Camera;
struct Varying {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) rect: vec4f,
    @location(1) @interpolate(flat) ab: vec4f,
    @location(2) @interpolate(flat) fill: vec4f,
    @location(3) @interpolate(flat) params: vec4f,
    @location(4) @interpolate(flat) c: vec2f,
}
@vertex fn vs(@builtin(vertex_index) i: u32, @location(0) rect: vec4f,
    @location(1) radii: vec4f, @location(2) fill: vec4f, @location(3) params: vec4f,
    @location(4) uv: vec4f) -> Varying {
    let k = camera.transform.x;
    let delta = camera.transform.yz;
    let panel = params.y == camera.viewport.z;
    let stroke = params.y == camera.viewport.w;
    var v: Varying;
    v.rect = rect * k + vec4f(delta,0,0);
    v.ab = radii*k + select(delta.xyxy,vec4f(0),panel);
    v.c = uv.xy*k + delta;
    v.fill = fill;
    v.params = vec4f(select(params.x, params.x*k, stroke),params.yzw);
    let corner = vec2f(f32(i & 1u), f32(i >> 1u));
    let p = v.rect.xy + corner * (v.rect.zw + 2.) - 1.;
    v.position = vec4f(p / camera.viewport.xy * vec2f(2,-2) + vec2f(-1,1),0,1);
    return v;
}
@fragment fn fs(v: Varying) -> @location(0) vec4f {
    let p = v.position.xy;
    var coverage: f32;
    if v.params.y == camera.viewport.z {
        let half_size = v.rect.zw * 0.5;
        let r = v.ab.x;
        let q = abs(p-v.rect.xy-half_size) - half_size + r;
        let distance = length(max(q,vec2f(0))) + min(max(q.x,q.y),0.) - r;
        coverage = clamp(0.5-distance,0.,1.);
    } else if v.params.y == camera.viewport.w {
        coverage = segment(p,v.ab.xy,v.ab.zw,v.params.x,v.params.z>0.);
    } else {
        coverage = triangle(p,v.ab.xy,v.ab.zw,v.c,u32(v.params.x));
    }
    return v.fill * coverage;
}
