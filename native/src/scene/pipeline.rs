use super::mesh::Vertex;
use super::textures::{COLOR, DEPTH, Textures};
use bytemuck::{Pod, Zeroable};
use egui_wgpu::RenderState;
use glam::{Mat4, Vec4};
use wgpu::*;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Scene {
    pub view: Mat4,
    pub light_near: Mat4,
    pub light_far: Mat4,
    pub eye: Vec4,
    pub quality: Vec4,
    pub flash: Vec4,
    pub volume: Vec4,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Instance {
    pub world: Mat4,
    pub tint: Vec4,
    pub flags: Vec4,
}
pub struct Programs {
    pub opaque: RenderPipeline,
    pub alpha: RenderPipeline,
    pub suns: [RenderPipeline; 2],
    pub camera: BindGroup,
    pub constants: Buffer,
    pub layout: BindGroupLayout,
}
impl Programs {
    pub fn new(rs: &RenderState) -> Self {
        let d = &rs.device;
        let module = d.create_shader_module(include_wgsl!("field.wgsl"));
        let layout = Textures::layout(d);
        let camera_layout = d.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("scene"),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX_FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: BufferSize::new(size_of::<Scene>() as u64),
                },
                count: None,
            }],
        });
        let constants = d.create_buffer(&BufferDescriptor {
            label: Some("scene constants"),
            size: size_of::<Scene>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera = d.create_bind_group(&BindGroupDescriptor {
            label: Some("scene"),
            layout: &camera_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: constants.as_entire_binding(),
            }],
        });
        let sun = d.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("shadow"),
            bind_group_layouts: &[Some(&camera_layout)],
            immediate_size: 0,
        });
        let main = d.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("materials"),
            bind_group_layouts: &[Some(&camera_layout), Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |entry: &str, shadow: bool, alpha: bool| {
            let targets = [Some(ColorTargetState {
                format: COLOR,
                blend: alpha.then_some(BlendState::ALPHA_BLENDING),
                write_mask: ColorWrites::ALL,
            })];
            d.create_render_pipeline(&RenderPipelineDescriptor{
                label:Some(entry),layout:Some(if shadow{&sun}else{&main}),
                vertex:VertexState{module:&module,entry_point:Some(entry),compilation_options:Default::default(),
                    buffers:&[Some(VertexBufferLayout{
                        array_stride:size_of::<Vertex>() as u64,step_mode:VertexStepMode::Vertex,
                        attributes:&vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Unorm8x4,3=>Unorm8x4]
                    }),Some(VertexBufferLayout{array_stride:size_of::<Instance>() as u64,step_mode:VertexStepMode::Instance,
                        attributes:&vertex_attr_array![4=>Float32x4,5=>Float32x4,6=>Float32x4,7=>Float32x4,8=>Float32x4,9=>Float32x4]})]
                },
                primitive:PrimitiveState{cull_mode:None,..Default::default()},
                depth_stencil:Some(DepthStencilState{format:DEPTH,depth_write_enabled:Some(!alpha),
                    depth_compare:Some(CompareFunction::LessEqual),stencil:Default::default(),
                    bias:if shadow{DepthBiasState{constant:2,slope_scale:1.55,clamp:0.}}else{Default::default()}}),
                multisample:Default::default(),
                fragment:(!shadow).then_some(FragmentState{module:&module,entry_point:Some("fragment"),
                    targets:&targets,compilation_options:Default::default()}),
                multiview_mask:None,cache:None
            })
        };
        Self {
            opaque: pipeline("vertex", false, false),
            alpha: pipeline("vertex", false, true),
            suns: [
                pipeline("near_shadow", true, false),
                pipeline("far_shadow", true, false),
            ],
            camera,
            constants,
            layout,
        }
    }
}

#[cfg(test)]
#[test]
fn material_passes_share_valid_wgsl() {
    use wgpu::naga::{
        front::wgsl,
        valid::{Capabilities, ValidationFlags, Validator},
    };
    let source = include_str!("field.wgsl");
    let module = wgsl::parse_str(source).unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
    Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
}
