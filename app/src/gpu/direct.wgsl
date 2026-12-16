// xy scales scene coordinates to clip space, zw translates them.
@group(0) @binding(0) var<uniform> camera: vec4f;

struct Output {
    @builtin(position) position: vec4f,
    @location(0) color: vec4f,
    @location(1) hole: vec2f,
}

@vertex fn vertex(@location(0) p: vec2f, @location(1) color: vec4f, @location(2) hole: vec2f) -> Output {
    return Output(vec4f(p * camera.xy + camera.zw, 0, 1), color, hole);
}

@fragment fn fragment(v: Output) -> @location(0) vec4f {
    // Labelled arrows leave a rectangular gap in item-local coordinates.
    if all(abs(v.hole) < vec2f(1)) { discard; }
    return v.color;
}
