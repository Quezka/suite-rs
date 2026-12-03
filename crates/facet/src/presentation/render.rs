//! 3d view on the gpu: egui paint callback -> model drawn offscreen (msaa + depth) in `prepare`, blitted into egui's pass in `paint`
//! (= python `viewport.py` paintGL) ; colours stay gamma-space like the gl version (target is unorm)

use std::sync::{Arc, Mutex};

use wgpu::util::DeviceExt;

const SAMPLES: u32 = 4;
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// one corner: pos, normal, rgba, barycentric (255 = 1), edge flags (255 = drawn)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Corner {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [u8; 4],
    pub bary: [u8; 4],
    pub flags: [u8; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LineVertex {
    pub pos: [f32; 3],
    pub color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniforms {
    pub mvp: [[f32; 4]; 4],
    pub view: [[f32; 4]; 4],
    pub base: [f32; 4],
    pub edge: [f32; 4],
    pub back: [f32; 4],
    pub section: [f32; 4],
    /// section_on, use_colors, smooth, ortho
    pub flags: [f32; 4],
    /// mode, all_edges, line px, _
    pub mode: [f32; 4],
}

/// what the ui hands the gpu each frame ; `version` changes => corners re-uploaded
#[derive(Default)]
pub struct Frame {
    pub version: u64,
    pub corners: Arc<Vec<Corner>>,
    pub uniforms: Uniforms,
    pub background: [f32; 4],
    /// depth-tested: grid
    pub lines: Vec<LineVertex>,
    /// blended after the model: section plane quad (triangles) + outline (lines)
    pub overlay_tris: Vec<LineVertex>,
    pub overlay_lines: Vec<LineVertex>,
    /// pixels
    pub size: [u32; 2],
    /// ask: copy the last picture back
    pub capture: bool,
    /// (w, h, rgba) once captured
    pub captured: Option<(u32, u32, Vec<u8>)>,
}

pub type Shared = Arc<Mutex<Frame>>;

pub struct Callback(pub Shared);

struct Targets {
    size: [u32; 2],
    msaa: wgpu::TextureView,
    depth: wgpu::TextureView,
    resolved: wgpu::Texture,
    resolved_view: wgpu::TextureView,
    blit_group: wgpu::BindGroup,
}

struct Gpu {
    model: wgpu::RenderPipeline,
    lines: wgpu::RenderPipeline,
    overlay_tris: wgpu::RenderPipeline,
    overlay_lines: wgpu::RenderPipeline,
    blit: wgpu::RenderPipeline,
    blit_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniforms: wgpu::Buffer,
    group: wgpu::BindGroup,
    corners: Option<(u64, wgpu::Buffer, u32)>,
    targets: Option<Targets>,
}

fn pipeline(device: &wgpu::Device, layout: &wgpu::PipelineLayout, module: &wgpu::ShaderModule, vs: &str, fs: &str,
            buffers: &[Option<wgpu::VertexBufferLayout>], topology: wgpu::PrimitiveTopology, blend: bool, depth_write: bool) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(vs),
        layout: Some(layout),
        vertex: wgpu::VertexState { module, entry_point: Some(vs), buffers, compilation_options: Default::default() },
        fragment: Some(wgpu::FragmentState {
            module, entry_point: Some(fs), compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: blend.then_some(wgpu::BlendState::ALPHA_BLENDING),
                                                     write_mask: wgpu::ColorWrites::ALL })],
        }),
        primitive: wgpu::PrimitiveState { topology, cull_mode: None, ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(depth_write), depth_compare: Some(wgpu::CompareFunction::LessEqual),
                                                      stencil: Default::default(), bias: Default::default() }),
        multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
        multiview_mask: None,
        cache: None,
    })
}

impl Gpu {
    fn new(device: &wgpu::Device) -> Gpu {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("facet"), source: wgpu::ShaderSource::Wgsl(include_str!("model.wgsl").into()) });
        let blit_module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("facet-blit"), source: wgpu::ShaderSource::Wgsl(include_str!("blit.wgsl").into()) });
        let ulayout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("facet-u"),
            entries: &[wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                                                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                                                    count: None }],
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor { label: Some("facet-u"), size: std::mem::size_of::<Uniforms>() as u64,
                                                                      usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("facet-u"), layout: &ulayout,
                                                                          entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() }] });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("facet"), bind_group_layouts: &[Some(&ulayout)], immediate_size: 0 });
        let corner = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Corner>() as u64, step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Unorm8x4, 3 => Unorm8x4, 4 => Unorm8x4],
        };
        let line = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<LineVertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4],
        };
        let model = pipeline(device, &layout, &module, "vs_model", "fs_model", &[Some(corner)], wgpu::PrimitiveTopology::TriangleList, false, true);
        let lines = pipeline(device, &layout, &module, "vs_line", "fs_line", &[Some(line.clone())], wgpu::PrimitiveTopology::LineList, true, true);
        let overlay_tris = pipeline(device, &layout, &module, "vs_line", "fs_line", &[Some(line.clone())], wgpu::PrimitiveTopology::TriangleList, true, false);
        let overlay_lines = pipeline(device, &layout, &module, "vs_line", "fs_line", &[Some(line.clone())], wgpu::PrimitiveTopology::LineList, true, false);
        let blit_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("facet-blit"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                                             ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                                                              view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                                             count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                                             ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let blit_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("facet-blit"), bind_group_layouts: &[Some(&blit_layout)], immediate_size: 0 });
        let blit = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("facet-blit"),
            layout: Some(&blit_pl),
            vertex: wgpu::VertexState { module: &blit_module, entry_point: Some("vs_blit"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &blit_module, entry_point: Some("fs_blit"), compilation_options: Default::default(),
                                                 targets: &[Some(wgpu::ColorTargetState { format: quezka_kit::glass::SCENE_FORMAT, blend: None,
                                                                                          write_mask: wgpu::ColorWrites::ALL })] }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        Gpu { model, lines, overlay_tris, overlay_lines, blit, blit_layout, sampler, uniforms, group, corners: None, targets: None }
    }

    fn ensure_targets(&mut self, device: &wgpu::Device, size: [u32; 2]) {
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let extent = wgpu::Extent3d { width: size[0].max(1), height: size[1].max(1), depth_or_array_layers: 1 };
        let tex = |label, format, samples, usage| device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label), size: extent, mip_level_count: 1, sample_count: samples, dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[],
        });
        let msaa = tex("facet-msaa", COLOR, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT).create_view(&Default::default());
        let depth = tex("facet-depth", DEPTH, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT).create_view(&Default::default());
        let resolved = tex("facet-picture", COLOR, 1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC);
        let resolved_view = resolved.create_view(&Default::default());
        let blit_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("facet-blit"), layout: &self.blit_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&resolved_view) },
                       wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) }],
        });
        self.targets = Some(Targets { size, msaa, depth, resolved, resolved_view, blit_group });
    }
}

impl egui_wgpu::CallbackTrait for Callback {
    fn prepare(&self, device: &wgpu::Device, queue: &wgpu::Queue, _screen: &egui_wgpu::ScreenDescriptor, encoder: &mut wgpu::CommandEncoder,
               resources: &mut egui_wgpu::CallbackResources) -> Vec<wgpu::CommandBuffer> {
        if !resources.contains::<Gpu>() {
            resources.insert(Gpu::new(device));
        }
        let gpu: &mut Gpu = resources.get_mut().unwrap();
        let mut frame = self.0.lock().unwrap();
        if frame.capture {
            frame.capture = false;
            frame.captured = gpu.targets.as_ref().and_then(|t| read_back(device, queue, &t.resolved, t.size));
        }
        gpu.ensure_targets(device, frame.size);
        if gpu.corners.as_ref().is_none_or(|(v, _, _)| *v != frame.version) {
            gpu.corners = (!frame.corners.is_empty()).then(|| {
                let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("facet-corners"), contents: bytemuck::cast_slice(&frame.corners),
                                                                                         usage: wgpu::BufferUsages::VERTEX });
                (frame.version, buffer, frame.corners.len() as u32)
            });
            if gpu.corners.is_none() {
                gpu.corners = None;
            }
        }
        queue.write_buffer(&gpu.uniforms, 0, bytemuck::bytes_of(&frame.uniforms));
        let make = |v: &[LineVertex]| (!v.is_empty()).then(|| device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("facet-lines"), contents: bytemuck::cast_slice(v), usage: wgpu::BufferUsages::VERTEX }));
        let (lines, tris, outline) = (make(&frame.lines), make(&frame.overlay_tris), make(&frame.overlay_lines));
        let t = gpu.targets.as_ref().unwrap();
        let bg = frame.background;
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("facet-3d"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.msaa, depth_slice: None, resolve_target: Some(&t.resolved_view),
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: bg[0] as f64, g: bg[1] as f64, b: bg[2] as f64, a: 1.0 }),
                                            store: wgpu::StoreOp::Discard },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }), stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &gpu.group, &[]);
            if let Some(b) = &lines {
                pass.set_pipeline(&gpu.lines);
                pass.set_vertex_buffer(0, b.slice(..));
                pass.draw(0..frame.lines.len() as u32, 0..1);
            }
            if let Some((_, b, n)) = &gpu.corners {
                pass.set_pipeline(&gpu.model);
                pass.set_vertex_buffer(0, b.slice(..));
                pass.draw(0..*n, 0..1);
            }
            if let Some(b) = &tris {
                pass.set_pipeline(&gpu.overlay_tris);
                pass.set_vertex_buffer(0, b.slice(..));
                pass.draw(0..frame.overlay_tris.len() as u32, 0..1);
            }
            if let Some(b) = &outline {
                pass.set_pipeline(&gpu.overlay_lines);
                pass.set_vertex_buffer(0, b.slice(..));
                pass.draw(0..frame.overlay_lines.len() as u32, 0..1);
            }
        }
        let _ = &t.resolved;
        vec![]
    }

    fn paint(&self, _info: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, resources: &egui_wgpu::CallbackResources) {
        let Some(gpu) = resources.get::<Gpu>() else { return };
        let Some(t) = &gpu.targets else { return };
        pass.set_pipeline(&gpu.blit);
        pass.set_bind_group(0, &t.blit_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// last picture -> rgba (previous frame's, already on the gpu)
fn read_back(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture, size: [u32; 2]) -> Option<(u32, u32, Vec<u8>)> {
    let [w, h] = [size[0].max(1), size[1].max(1)];
    let row = (w * 4).div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some("facet-read"), size: u64::from(row * h),
                                                                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("facet-read") });
    encoder.copy_texture_to_buffer(texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo { buffer: &buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 });
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
    let data = slice.get_mapped_range().ok()?;
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let start = (y * row) as usize;
        pixels.extend_from_slice(&data[start..start + (w * 4) as usize]);
    }
    Some((w, h, pixels))
}

/// per-corner data from positions (+ colours, smooth normals, outline flags)
pub fn corners(positions: &[f32], colors: Option<&[u8]>, normals: Option<&[f32]>, edge_codes: Option<&[u8]>) -> Vec<Corner> {
    let n = positions.len() / 3;
    let mut out = Vec::with_capacity(n);
    for c in 0..n {
        let tri = c / 3;
        let k = c % 3;
        let pos = [positions[c * 3], positions[c * 3 + 1], positions[c * 3 + 2]];
        let normal = normals.map(|v| [v[c * 3], v[c * 3 + 1], v[c * 3 + 2]]).unwrap_or([0.0, 0.0, 1.0]);
        let color = colors.map(|v| [v[c * 3], v[c * 3 + 1], v[c * 3 + 2], 255]).unwrap_or([200, 200, 200, 255]);
        let mut bary = [0u8; 4];
        bary[k] = 255;
        let code = edge_codes.map(|e| e[tri]).unwrap_or(0b111);
        let flags = [if code & 1 != 0 { 255 } else { 0 }, if code & 2 != 0 { 255 } else { 0 }, if code & 4 != 0 { 255 } else { 0 }, 0];
        out.push(Corner { pos, normal, color, bary, flags });
    }
    out
}
