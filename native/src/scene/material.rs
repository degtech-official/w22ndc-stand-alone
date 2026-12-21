//! Mipmapped procedural material shared by cast metal, paint and stone.
//! A material is immutable. Switching shadows must never rebuild the paint.
use super::textures::{COLOR, texture, upload};
use crate::adaptive::Path;
use crossbeam_channel::{Receiver, bounded};
use wgpu::*;

fn grain(n: u32) -> u32 {
    let mut x = n.wrapping_add(772926757);
    x = (x ^ (x >> 16)).wrapping_mul(2246822519);
    x = (x ^ (x >> 13)).wrapping_mul(3266489917);
    x ^ (x >> 16)
}
fn paint(size: usize) -> Vec<[u8; 4]> {
    let field: Vec<_> = (0..65536).map(grain).collect();
    let mut data = Vec::with_capacity(size * size);
    let octave = |x: usize, y: usize, k: usize| {
        // Only 32 lattice points span the coarse octave. Its last cell
        // interpolates to the first, exactly as on the GPU.
        let mask = (size >> k) - 1;
        let i = (x >> k) & mask;
        let j = (y >> k) & mask;
        let u = x & ((1 << k) - 1);
        let v = y & ((1 << k) - 1);
        let at = |x: usize, y: usize| (field[(x & mask) + ((y & mask) << 8)] & 255) as usize;
        let a = (at(i, j) * ((1 << k) - u) + at(i + 1, j) * u) >> k;
        let b = (at(i, j + 1) * ((1 << k) - u) + at(i + 1, j + 1) * u) >> k;
        (a * ((1 << k) - v) + b * v) >> k
    };
    let k = size.ilog2() as usize - 8;
    for y in 0..size {
        for x in 0..size {
            let grit = grain((65536 + y * size + x) as u32);
            let wide = octave(x, y, k + 3);
            let fine = octave(x, y, k);
            let score = if field[((y & 255) << 8) + ((x >> (k + 3)) & 255)].is_multiple_of(55) {
                35
            } else {
                0
            };
            data.push([
                grit as u8,
                ((2 * wide + fine) / 3) as u8,
                ((fine + ((grit >> 8) & 255) as usize) / 2) as u8,
                ((grit >> 16) as u8).saturating_sub(score),
            ]);
        }
    }
    data
}
fn smaller(data: &mut [[u8; 4]], w: usize) {
    for y in 0..w / 2 {
        for x in 0..w / 2 {
            let a = 2 * (x + y * w);
            data[x + y * (w / 2)] = std::array::from_fn(|c| {
                ((data[a][c] as u16
                    + data[a + 1][c] as u16
                    + data[a + w][c] as u16
                    + data[a + w + 1][c] as u16
                    + 2)
                    / 4) as u8
            });
        }
    }
}
fn on_processor(d: &Device, q: &Queue, size: u32) -> TextureView {
    let mut w = size as usize;
    let mut data = paint(w);
    let tile = texture(
        d,
        "cast metal",
        COLOR,
        [size; 2],
        1,
        size.ilog2() + 1,
        TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
    );
    for lod in 0..=size.ilog2() {
        upload(q, &tile, lod, w as u32, 4, bytemuck::cast_slice(&data[..w * w]));
        smaller(&mut data, w);
        w /= 2
    }
    tile.create_view(&Default::default())
}
struct Bake {
    fill: ComputePipeline,
    mips: ComputePipeline,
}
impl Bake {
    fn new(d: &Device) -> Option<Self> {
        let limits = d.limits();
        if limits.max_storage_textures_per_shader_stage == 0
            || limits.max_compute_invocations_per_workgroup < 64
            || limits.max_compute_workgroup_size_x < 8
            || limits.max_compute_workgroup_size_y < 8
            || limits.max_compute_workgroups_per_dimension < 256
        {
            return None;
        }
        let errors = d.push_error_scope(ErrorFilter::Validation);
        let module = d.create_shader_module(include_wgsl!("material.wgsl"));
        let compile = |entry| {
            d.create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some("material"),
                layout: None,
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let result = Self {
            fill: compile("coat"),
            mips: compile("reduce"),
        };
        if let Some(e) = pollster::block_on(errors.pop()) {
            if cfg!(debug_assertions) {
                eprintln!("Material: {e}")
            }
            return None;
        }
        Some(result)
    }
    fn on_graphics(&self, d: &Device, q: &Queue, size: u32) -> Texture {
        let mut usage = TextureUsages::TEXTURE_BINDING | TextureUsages::STORAGE_BINDING;
        if cfg!(test) {
            usage |= TextureUsages::COPY_SRC
        }
        let tile = texture(d, "cast metal", COLOR, [size; 2], 1, size.ilog2() + 1, usage);
        let mut encoder = d.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("material mips"),
        });
        let view = |n| {
            tile.create_view(&TextureViewDescriptor {
                base_mip_level: n,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let mut previous = None;
        for lod in 0..=size.ilog2() {
            let out = view(lod);
            let mut entries = vec![BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(&out),
            }];
            if let Some(ref large) = previous {
                entries.push(BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(large),
                })
            }
            let pipeline = if lod == 0 { &self.fill } else { &self.mips };
            let group = d.create_bind_group(&BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &entries,
            });
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &group, &[]);
            let n = (size >> lod).div_ceil(8);
            pass.dispatch_workgroups(n, n, 1);
            drop(pass);
            previous = Some(out)
        }
        q.submit([encoder.finish()]);
        tile
    }
}
// Channels are aerial albedo, tangent X/Z and close gravel albedo.
// The 11 precomputed mip levels are shared across all quality settings.
fn ground(d: &Device, q: &Queue) -> TextureView {
    const EDGE: u32 = 1024;
    const LEVELS: u32 = EDGE.ilog2() + 1;
    const BYTES: usize = ((EDGE as usize * EDGE as usize * 4 - 1) / 3) * 4;
    static DATA: &[u8; BYTES] = include_bytes!("quarry.bin");
    let tile = texture(
        d,
        "plateau",
        COLOR,
        [EDGE; 2],
        1,
        LEVELS,
        TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
    );
    let mut remaining = &DATA[..];
    for mip in 0..LEVELS {
        let w = EDGE >> mip;
        let (level, next) = remaining.split_at((w * w * 4) as usize);
        upload(q, &tile, mip, w, 4, level);
        remaining = next;
    }
    debug_assert!(remaining.is_empty());
    tile.create_view(&Default::default())
}

pub(super) struct Materials {
    ground: TextureView,
    cache: [Option<TextureView>; 3],
    worker: Option<Receiver<(u8, TextureView)>>,
    program: Option<Bake>,
    current: u8,
}
impl Materials {
    pub fn new(d: &Device, q: &Queue) -> Self {
        let program = Bake::new(d);
        let base = if let Some(b) = &program {
            b.on_graphics(d, q, 512).create_view(&Default::default())
        } else {
            on_processor(d, q, 512)
        };
        Self {
            ground: ground(d, q),
            cache: [Some(base), None, None],
            worker: None,
            program,
            current: 0,
        }
    }
    pub fn views(&self) -> [&TextureView; 2] {
        [self.cache[self.current as usize].as_ref().unwrap(), &self.ground]
    }
    pub fn busy(&self) -> bool {
        self.worker.is_some()
    }
    pub fn select(&mut self, d: &Device, q: &Queue, n: u8, path: Path, pressure: bool) -> u8 {
        if pressure {
            self.worker = None;
            self.cache[1] = None;
            self.cache[2] = None;
            self.current = 0;
            return 0;
        }
        if let Some(rx) = &self.worker {
            match rx.try_recv() {
                Ok((level, tile)) => {
                    self.cache[level as usize] = Some(tile);
                    self.worker = None
                }
                Err(crossbeam_channel::TryRecvError::Disconnected) => self.worker = None,
                Err(_) => {}
            }
        }
        if self.cache[n as usize].is_none() && self.worker.is_none() {
            let size = 512u32 << n;
            if let Some(b) = &self.program
                && matches!(path, Path::Balanced | Path::Graphics)
            {
                let tile = b.on_graphics(d, q, size);
                self.cache[n as usize] = Some(tile.create_view(&Default::default()));
            } else {
                let (d, q) = (d.clone(), q.clone());
                let (send, worker) = bounded(1);
                if std::thread::Builder::new()
                    .name("Material".into())
                    .spawn(move || {
                        let _ = send.send((n, on_processor(&d, &q, size)));
                    })
                    .is_ok()
                {
                    self.worker = Some(worker)
                }
            }
        }
        if self.cache[n as usize].is_some() {
            self.current = n
        }
        self.current
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn procedural_paint_matches_every_mip() {
        let _lock = crate::scene::GRAPHICS_TEST.lock().unwrap();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let Ok(adapter) =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        else {
            eprintln!("No hardware adapter, device-only test skipped");
            return;
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let tile = Bake::new(&device).unwrap().on_graphics(&device, &queue, 512);
        let mut truth = paint(512);
        let mut pixels = 0;
        for i in 0..=9 {
            let side = 512 >> i;
            let pitch = (side * 4u32).next_multiple_of(256);
            let read = device.create_buffer(&BufferDescriptor {
                label: None,
                size: u64::from(side * pitch),
                usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let mut encoder = device.create_command_encoder(&Default::default());
            encoder.copy_texture_to_buffer(
                TexelCopyTextureInfo {
                    texture: &tile,
                    mip_level: i,
                    origin: Origin3d::ZERO,
                    aspect: TextureAspect::All,
                },
                TexelCopyBufferInfo {
                    buffer: &read,
                    layout: TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(pitch),
                        rows_per_image: None,
                    },
                },
                Extent3d {
                    width: side,
                    height: side,
                    depth_or_array_layers: 1,
                },
            );
            queue.submit([encoder.finish()]);
            let (tx, rx) = std::sync::mpsc::channel();
            read.slice(..)
                .map_async(MapMode::Read, move |ok| tx.send(ok).unwrap());
            device.poll(PollType::wait_indefinitely()).unwrap();
            rx.recv().unwrap().unwrap();
            let bytes = read.slice(..).get_mapped_range().unwrap();
            for y in 0..side as usize {
                let row = y * pitch as usize;
                for x in 0..side as usize {
                    let k = row + x * 4;
                    assert_eq!(
                        &bytes[k..k + 4],
                        &truth[y * side as usize + x],
                        "texel {x},{y} level {i}"
                    );
                    pixels += 1;
                }
            }
            drop(bytes);
            read.unmap();
            smaller(&mut truth, side as usize)
        }
        eprintln!("{:?} {pixels} matching texels", adapter.get_info().backend);
    }
}
