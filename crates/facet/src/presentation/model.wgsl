// facet model + lines + blit (= python shaders.py, glsl 1.20 -> wgsl)

struct U {
    mvp: mat4x4<f32>,
    view: mat4x4<f32>,
    base: vec4<f32>,
    edge: vec4<f32>,
    back: vec4<f32>,
    // plane normal + offset: beyond = cut away
    section: vec4<f32>,
    // section_on, use_colors, smooth, ortho
    flags: vec4<f32>,
    // mode (0 solid, 1 edges, 2 wire), all_edges, line px, _
    mode: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: U;

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) bary: vec4<f32>,
    @location(4) eflags: vec4<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) view_pos: vec3<f32>,
    @location(2) normal: vec3<f32>,
    @location(3) color: vec3<f32>,
    @location(4) bary: vec3<f32>,
    @location(5) eflags: vec3<f32>,
};

@vertex
fn vs_model(v: VIn) -> VOut {
    var o: VOut;
    o.world = v.pos;
    o.view_pos = (u.view * vec4<f32>(v.pos, 1.0)).xyz;
    o.normal = (u.view * vec4<f32>(v.normal, 0.0)).xyz;
    o.color = v.color.rgb;
    o.bary = v.bary.xyz;
    o.eflags = v.eflags.xyz;
    o.clip = u.mvp * vec4<f32>(v.pos, 1.0);
    return o;
}

@fragment
fn fs_model(i: VOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    if (u.flags.x > 0.5 && dot(i.world, u.section.xyz) > u.section.w) {
        discard;
    }
    // 0 on an edge, 1 away ; only counted edges take part
    let d = fwidth(i.bary) * u.mode.z;
    let away = smoothstep(vec3<f32>(0.0), d, i.bary);
    let counted = mix(vec3<f32>(1.0), away, mix(i.eflags, vec3<f32>(1.0), u.mode.y));
    let edge = 1.0 - min(counted.x, min(counted.y, counted.z));
    if (u.mode.x > 1.5) {
        if (edge < 0.05) {
            discard;
        }
        return vec4<f32>(u.edge.rgb, 1.0);
    }
    let flat_n = normalize(cross(dpdx(i.view_pos), dpdy(i.view_pos)));
    var n = select(flat_n, normalize(i.normal), u.flags.z > 0.5);
    let to_eye = select(normalize(-i.view_pos), vec3<f32>(0.0, 0.0, 1.0), u.flags.w > 0.5);
    if (dot(n, to_eye) < 0.0) {
        n = -n;
    }
    let key = normalize(vec3<f32>(0.35, 0.55, 1.0));
    let fill = normalize(vec3<f32>(-0.7, -0.25, 0.45));
    let hemi = 0.5 + 0.5 * n.y;
    let light = 0.30 + 0.20 * hemi + 0.58 * max(dot(n, key), 0.0) + 0.16 * max(dot(n, fill), 0.0);
    let base = select(u.base.rgb, i.color, u.flags.y > 0.5);
    var colour = base * light;
    let shine = pow(max(dot(reflect(-key, n), to_eye), 0.0), 40.0) * 0.20;
    colour = colour + vec3<f32>(shine);
    if (u.flags.x > 0.5 && !front) {
        colour = u.back.rgb * (0.55 + 0.45 * max(dot(n, key), 0.0));
    }
    if (u.mode.x > 0.5) {
        colour = mix(colour, u.edge.rgb, edge * 0.9);
    }
    return vec4<f32>(colour, 1.0);
}

struct LIn {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct LOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_line(v: LIn) -> LOut {
    var o: LOut;
    o.clip = u.mvp * vec4<f32>(v.pos, 1.0);
    o.color = v.color;
    return o;
}

@fragment
fn fs_line(i: LOut) -> @location(0) vec4<f32> {
    return i.color;
}

