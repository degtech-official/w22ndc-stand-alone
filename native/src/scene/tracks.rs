use bytemuck::{Pod, Zeroable};
use glam::Mat4;
use wgpu::*;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Loop {
    pub base: Mat4,
    pub dims: [f32; 4],
    pub motion: [f32; 2],
    pub first: u32,
    pub count: u32,
    pub fine: u32,
    pub reserved: [u32; 3],
}
const LIMIT: usize = 512;
pub(super) struct Tracks {
    program: ComputePipeline,
    input: Buffer,
    group: Option<BindGroup>,
    jobs: Vec<Loop>,
    pub extra: usize,
}
impl Tracks {
    pub fn new(d: &Device) -> Option<Self> {
        let limits = d.limits();
        if limits.max_storage_buffers_per_shader_stage < 2
            || limits.max_compute_workgroup_size_x < 64
            || limits.max_compute_workgroups_per_dimension < LIMIT as u32
        {
            return None;
        }
        let errors = d.push_error_scope(ErrorFilter::Validation);
        let module = d.create_shader_module(include_wgsl!("tracks.wgsl"));
        let program = d.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("animate treads"),
            layout: None,
            module: &module,
            entry_point: Some("move_links"),
            compilation_options: Default::default(),
            cache: None,
        });
        if let Some(e) = pollster::block_on(errors.pop()) {
            if cfg!(debug_assertions) {
                eprintln!("Tracks: {e}")
            }
            return None;
        }
        let input = d.create_buffer(&BufferDescriptor {
            label: Some("track loops"),
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            size: (size_of::<Loop>() * LIMIT) as u64,
            mapped_at_creation: false,
        });
        Some(Self {
            program,
            input,
            group: None,
            jobs: vec![],
            extra: 0,
        })
    }
    pub fn clear(&mut self) {
        self.jobs.clear();
        self.extra = 0
    }
    pub fn invalidate(&mut self) {
        self.group = None;
    }
    pub fn add(&mut self, mut job: Loop) -> bool {
        if self.jobs.len() >= LIMIT || job.count > 128 {
            return false;
        }
        job.first = self.extra as u32;
        self.extra += job.count as usize * (1 + job.fine as usize);
        self.jobs.push(job);
        true
    }
    pub fn dispatch(
        &mut self,
        d: &Device,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        out: &Buffer,
        start: usize,
        query: Option<&QuerySet>,
    ) {
        if self.jobs.is_empty() {
            return;
        }
        let group = self.group.get_or_insert_with(|| {
            d.create_bind_group(&BindGroupDescriptor {
                label: Some("animated links"),
                layout: &self.program.get_bind_group_layout(0),
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: self.input.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: out.as_entire_binding(),
                    },
                ],
            })
        });
        for job in &mut self.jobs {
            job.first += start as u32
        }
        queue.write_buffer(&self.input, 0, bytemuck::cast_slice(&self.jobs));
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some("tread motion"),
            timestamp_writes: query.map(|query_set| ComputePassTimestampWrites {
                query_set,
                beginning_of_pass_write_index: Some(0),
                end_of_pass_write_index: None,
            }),
        });
        pass.set_pipeline(&self.program);
        pass.set_bind_group(0, &*group, &[]);
        pass.dispatch_workgroups(2, self.jobs.len() as u32, 1);
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn layout_and_program() {
        use wgpu::naga::{
            front::wgsl,
            valid::{Capabilities, ValidationFlags, Validator},
        };
        assert_eq!(size_of::<super::Loop>(), 112);
        let code = include_str!("tracks.wgsl");
        let module = wgsl::parse_str(code).unwrap_or_else(|e| panic!("{}", e.emit_to_string(code)));
        Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .unwrap();
    }
}
