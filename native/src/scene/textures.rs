use egui_wgpu::RenderState;
use w22_protocol::state::GRID;
use wgpu::*;

pub const DEPTH: TextureFormat = TextureFormat::Depth32Float;
pub const COLOR: TextureFormat = TextureFormat::Rgba8Unorm;
pub fn texture(
    device: &Device,
    label: &str,
    format: TextureFormat,
    wh: [u32; 2],
    layers: u32,
    mips: u32,
    usage: TextureUsages,
) -> Texture {
    device.create_texture(&TextureDescriptor {
        label: Some(label),
        size: Extent3d {
            width: wh[0],
            height: wh[1],
            depth_or_array_layers: layers,
        },
        mip_level_count: mips,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

pub(super) fn upload(queue: &Queue, to: &Texture, level: u32, w: u32, channels: u32, data: &[u8]) {
    queue.write_texture(
        TexelCopyTextureInfo {
            texture: to,
            mip_level: level,
            origin: Origin3d::ZERO,
            aspect: TextureAspect::All,
        },
        data,
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(channels * w),
            rows_per_image: None,
        },
        Extent3d {
            width: w,
            height: w,
            depth_or_array_layers: 1,
        },
    );
}

pub struct Textures {
    pub config: [u8; 2],
    pub depth: [TextureView; 2],
    pub group: BindGroup,
    fog: Texture,
    visibility: Vec<u8>,
}
impl Textures {
    pub fn layout(d: &Device) -> BindGroupLayout {
        let entry = |binding, ty| BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let image = BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        };
        let sampler = BindingType::Sampler(SamplerBindingType::Filtering);
        d.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("terrain, visibility and light"),
            entries: &[
                entry(
                    0,
                    BindingType::Texture {
                        sample_type: TextureSampleType::Depth,
                        view_dimension: TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                ),
                entry(1, BindingType::Sampler(SamplerBindingType::Comparison)),
                entry(2, image),
                entry(3, sampler),
                entry(4, image),
                entry(5, sampler),
                entry(6, image),
            ],
        })
    }
    pub fn new(
        rs: &RenderState,
        layout: &BindGroupLayout,
        config: [u8; 2],
        [paint, stone]: [&TextureView; 2],
    ) -> Self {
        let d = &rs.device;
        let width = [1, 1024, 1536][config[1] as usize];
        let map = texture(
            d,
            "sun",
            DEPTH,
            [width; 2],
            2,
            1,
            TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT,
        );
        let depth = std::array::from_fn(|i| {
            map.create_view(&TextureViewDescriptor {
                dimension: Some(TextureViewDimension::D2),
                base_array_layer: i as u32,
                array_layer_count: Some(1),
                ..Default::default()
            })
        });
        let shadows = map.create_view(&TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2Array),
            ..Default::default()
        });
        let fog = texture(
            d,
            "survey",
            TextureFormat::R8Unorm,
            [GRID as u32; 2],
            1,
            1,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        );
        let observed = fog.create_view(&Default::default());
        let linear = SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        };
        let comparison = d.create_sampler(&SamplerDescriptor {
            compare: Some(CompareFunction::LessEqual),
            ..linear.clone()
        });
        let bilinear = d.create_sampler(&linear);
        let repeat = d.create_sampler(&SamplerDescriptor {
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            mipmap_filter: MipmapFilterMode::Linear,
            ..linear
        });
        let group = d.create_bind_group(&BindGroupDescriptor {
            label: Some("field"),
            layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&shadows),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&comparison),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(paint),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::Sampler(&repeat),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: BindingResource::TextureView(&observed),
                },
                BindGroupEntry {
                    binding: 5,
                    resource: BindingResource::Sampler(&bilinear),
                },
                BindGroupEntry {
                    binding: 6,
                    resource: BindingResource::TextureView(stone),
                },
            ],
        });
        Self {
            depth,
            config,
            group,
            fog,
            visibility: Vec::new(),
        }
    }
    pub fn update(&mut self, queue: &Queue, grid: &[u8]) {
        if grid.len() != GRID * GRID || grid == self.visibility {
            return;
        }
        self.visibility.clear();
        self.visibility.extend_from_slice(grid);
        let bytes: Vec<_> = grid
            .iter()
            .map(|&v| match v {
                2 => 255,
                1 => 128,
                _ => 0,
            })
            .collect();
        upload(queue, &self.fog, 0, GRID as u32, 1, &bytes);
    }
}
