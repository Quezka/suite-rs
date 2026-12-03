// resolved 3d picture -> egui's pass


@group(0) @binding(0) var pic: texture_2d<f32>;
@group(0) @binding(1) var pic_sampler: sampler;

struct BOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_blit(@builtin(vertex_index) k: u32) -> BOut {
    var o: BOut;
    let x = f32((k << 1u) & 2u);
    let y = f32(k & 2u);
    o.clip = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    o.uv = vec2<f32>(x, y);
    return o;
}

@fragment
fn fs_blit(i: BOut) -> @location(0) vec4<f32> {
    return textureSample(pic, pic_sampler, i.uv);
}
