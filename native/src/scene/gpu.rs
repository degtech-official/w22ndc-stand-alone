use super::material::Materials;
use super::{
    layout::Catalog,
    mesh::{Asset, Key, Node},
    pipeline::{Instance, Programs, Scene},
    textures::*,
};
use super::{
    timing::Timer,
    tracks::{Loop, Tracks},
};
use crate::{adaptive::Path as Work, profile::Quality};
use crossbeam_channel::{Receiver, Sender, bounded};
use egui_wgpu::RenderState;
use glam::{Mat4, Vec3, Vec4};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use w22_protocol::terrain::Map;
use wgpu::*;

struct Batch {
    node: Node,
    pose: Mat4,
    // A contact shadow and sparks can share the same plane.
    jobs: [Vec<Instance>; 2],
    spans: [Range<u32>; 2],
}
struct Model {
    vertices: Buffer,
    indices: Buffer,
    parts: Vec<Batch>,
    origin: Mat4,
    last_used: u64,
    last_drawn: u64,
}

impl Model {
    fn upload(rs: &RenderState, src: Asset) -> anyhow::Result<Self> {
        // Avoid persistent CPU mapping on discrete adapters. If allocation is
        // denied, drop the pair before issuing any write and reduce LOD.
        let device = &rs.device;
        let alloc = |label, size, usage| {
            device.create_buffer(&BufferDescriptor {
                label: Some(label),
                size,
                usage: usage | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let v = bytemuck::cast_slice::<_, u8>(&src.vertices);
        let i = bytemuck::cast_slice::<_, u8>(&src.triangles);
        anyhow::ensure!(!v.is_empty() && !i.is_empty(), "Пустая геометрия");
        let memory = device.push_error_scope(ErrorFilter::OutOfMemory);
        let check = device.push_error_scope(ErrorFilter::Validation);
        let vertices = alloc("mesh positions", v.len() as u64, BufferUsages::VERTEX);
        let indices = alloc("mesh elements", i.len() as u64, BufferUsages::INDEX);
        let validation = pollster::block_on(check.pop());
        let insufficient = pollster::block_on(memory.pop());
        if let Some(e) = validation.or(insufficient) {
            anyhow::bail!("{e}")
        }
        rs.queue.write_buffer(&vertices, 0, v);
        rs.queue.write_buffer(&indices, 0, i);
        let parts = src
            .nodes
            .into_iter()
            .map(|node| Batch {
                node,
                pose: Mat4::IDENTITY,
                jobs: Default::default(),
                spans: Default::default(),
            })
            .collect();
        Ok(Self {
            vertices,
            indices,
            parts,
            origin: src.origin,
            last_used: 0,
            last_drawn: 0,
        })
    }
    fn issue_links(&self, pass: &mut RenderPass<'_>, links: &Range<u32>) {
        if links.is_empty() {
            return;
        }
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), IndexFormat::Uint32);
        pass.draw_indexed(self.parts[0].node.range.clone(), 0, links.clone());
    }
    fn issue_land(&self, pass: &mut RenderPass<'_>, sections: &[Range<u32>]) {
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), IndexFormat::Uint32);
        let instances = &self.parts[0].spans[0];
        for span in sections {
            pass.draw_indexed(span.clone(), 0, instances.clone())
        }
    }
    fn issue(&self, pass: &mut RenderPass<'_>, layer: usize) {
        let mut ready = false;
        for b in &self.parts {
            let range = &b.spans[layer];
            if range.is_empty() {
                continue;
            }
            if !ready {
                pass.set_vertex_buffer(0, self.vertices.slice(..));
                pass.set_index_buffer(self.indices.slice(..), IndexFormat::Uint32);
                ready = true;
            }
            pass.draw_indexed(b.node.range.clone(), 0, range.clone());
        }
    }
}

struct Target {
    image: TextureView,
    depth: TextureView,
    wh: [u32; 2],
    id: egui::TextureId,
}
impl Target {
    fn allocate(rs: &RenderState, wh: [u32; 2], replace: Option<egui::TextureId>) -> Self {
        let alloc = |label, format, usage| {
            texture(
                &rs.device,
                label,
                format,
                wh,
                1,
                1,
                TextureUsages::RENDER_ATTACHMENT | usage,
            )
            .create_view(&Default::default())
        };
        let usage = TextureUsages::TEXTURE_BINDING;
        #[cfg(test)]
        let usage = usage | TextureUsages::COPY_SRC;
        let image = alloc("offscreen", COLOR, usage);
        let depth = alloc("depth", DEPTH, TextureUsages::empty());
        let mut renderer = rs.renderer.write();
        let id = if let Some(id) = replace {
            renderer.update_egui_texture_from_wgpu_texture(&rs.device, &image, FilterMode::Linear, id);
            id
        } else {
            renderer.register_native_texture(&rs.device, &image, FilterMode::Linear)
        };
        Self { image, depth, wh, id }
    }
}

pub struct Gpu {
    rs: RenderState,
    programs: Programs,
    textures: Textures,
    materials: Materials,
    geometry: BTreeMap<Key, Model>,
    missing: BTreeSet<Key>,
    // Only missing geometry in this frame matters to the assembly preview.
    pub(super) incomplete: bool,
    request: Sender<Key>,
    loaded: Receiver<(Key, anyhow::Result<Asset>)>,
    pending: BTreeSet<Key>,
    serial: u64,
    screen: Target,
    instances: Buffer,
    list: Vec<Instance>,
    terrain: Option<u64>,
    pub error: Option<String>,
    pressure: bool,
    pub path: Work,
    tracks: Option<Tracks>,
    cpu_links: u32,
    timer: Option<Timer>,
    land: Vec<Range<u32>>,
}
impl Drop for Gpu {
    fn drop(&mut self) {
        self.rs.renderer.write().free_texture(&self.screen.id);
    }
}
fn instances(device: &Device, count: usize) -> Buffer {
    device.create_buffer(&BufferDescriptor {
        label: Some("instance transforms"),
        size: (size_of::<Instance>() * count) as u64,
        usage: BufferUsages::COPY_DST | BufferUsages::VERTEX | BufferUsages::STORAGE,
        mapped_at_creation: false,
    })
}

impl Gpu {
    pub fn new(rs: &RenderState, root: &Path, book: Arc<Catalog>, q: Quality) -> Self {
        let programs = Programs::new(rs);
        let materials = Materials::new(&rs.device, &rs.queue);
        let textures = Textures::new(rs, &programs.layout, [0, q.shadows], materials.views());
        let mut geometry = BTreeMap::new();
        let mut pressure = false;
        for (k, a) in [(Key::Cube, Asset::cube()), (Key::Plane, Asset::plane())] {
            if let Ok(mesh) = Model::upload(rs, a) {
                geometry.insert(k, mesh);
            } else {
                pressure = true
            }
        }
        let root = root.to_path_buf();
        let (request, rx) = bounded::<Key>(256);
        let (tx, loaded) = bounded(8);
        let thread = std::thread::Builder::new()
            .name("geometry".into())
            .spawn(move || {
                for key in rx {
                    let result = key.load(&root, &book);
                    if tx.send((key, result)).is_err() {
                        break;
                    }
                }
            });
        Self {
            rs: rs.clone(),
            programs,
            textures,
            materials,
            geometry,
            missing: Default::default(),
            incomplete: false,
            request,
            loaded,
            pending: Default::default(),
            serial: 0,
            screen: Target::allocate(rs, [8, 8], None),
            instances: instances(&rs.device, 512),
            list: Vec::new(),
            terrain: None,
            error: thread.err().map(|e| e.to_string()),
            pressure,
            path: Work::Balanced,
            land: Vec::new(),
            tracks: Tracks::new(&rs.device),
            cpu_links: 0,
            timer: Timer::new(&rs.device, &rs.queue),
        }
    }
    pub fn time(&mut self) -> Option<f32> {
        self.timer.as_mut().and_then(|timer| timer.last.take())
    }
    pub fn links(&mut self, job: Loop) -> bool {
        if self.pressure {
            return false;
        }
        // Uploading thousands of CPU transforms per frame costs more than
        // computing them on the GPU. Keep a small, bounded CPU share even
        // when the adapter is busy. Fallback works without compute support.
        if self.path == Work::Processor {
            let count = job.count * (1 + job.fine);
            if self.cpu_links + count <= 2048 {
                self.cpu_links += count;
                return false;
            }
        }
        self.tracks.as_mut().is_some_and(|t| t.add(job))
    }
    pub fn clip_terrain(&mut self, cam: &super::camera::Camera) {
        super::terrain::spans(cam, self.path, &mut self.land)
    }
    pub fn busy(&self) -> bool {
        !self.pending.is_empty() || self.materials.busy()
    }
    pub fn quality(&self, q: Quality) -> Quality {
        if self.pressure { Quality::level(0) } else { q }
    }
    /// Keep close silhouettes intact on the economy profile. The memory
    /// fallback must never request geometry it cannot retain.
    pub(super) fn model_tier(&self, q: Quality, pixels: f32) -> u8 {
        if self.pressure || pixels < 42. {
            0
        } else if q.models == 0 {
            u8::from(pixels >= 156.)
        } else if q.models >= 2 && pixels > 132. {
            2
        } else {
            1
        }
    }
    fn recover(&mut self, reason: anyhow::Error) {
        if cfg!(debug_assertions) {
            eprintln!("Reduced GPU memory usage: {reason}")
        }
        self.geometry.retain(|k, _| {
            matches!(
                k,
                Key::Cube | Key::Plane | Key::Terrain | Key::Model(_, 0) | Key::Support(_, false)
            )
        });
        self.error = Some("Мало видеопамяти. Включено экономное качество.".into());
        self.pressure = true;
    }
    pub fn begin(&mut self, q: Quality, map: Option<&Map>, visible: &[u8]) {
        self.serial += 1;
        self.incomplete = false;
        self.cpu_links = 0;
        if let Some(t) = &mut self.tracks {
            t.clear()
        }
        self.land.clear();
        let level = self.materials.select(
            &self.rs.device,
            &self.rs.queue,
            q.materials,
            self.path,
            self.pressure,
        );
        let config = [level, q.shadows];
        if self.textures.config != config {
            self.textures = Textures::new(&self.rs, &self.programs.layout, config, self.materials.views());
        }
        self.textures.update(&self.rs.queue, visible);
        if let Some(map) = map
            && self.terrain != Some(map.seed)
        {
            match Model::upload(&self.rs, Asset::terrain(map)) {
                Ok(mesh) => {
                    self.geometry.insert(Key::Terrain, mesh);
                    self.terrain = Some(map.seed);
                }
                Err(e) => self.recover(e),
            }
        }
        // Keep texture uploads and high-detail decoding out of the input path.
        let start = Instant::now();
        while let Ok((key, result)) = self.loaded.try_recv() {
            self.pending.remove(&key);
            if self.pressure && matches!(key, Key::Model(_, 1..) | Key::Support(_, true)) {
                continue;
            }
            match result {
                Ok(asset) => match Model::upload(&self.rs, asset) {
                    Ok(mut model) => {
                        model.last_used = self.serial;
                        self.geometry.insert(key, model);
                    }
                    Err(e) => {
                        self.missing.insert(key);
                        self.recover(e);
                        break;
                    }
                },
                Err(e) => {
                    self.error = Some(format!("{key:?} · {e}"));
                    self.missing.insert(key);
                }
            }
            if start.elapsed() > Duration::from_millis(3) {
                break;
            }
        }
    }
    fn ready(&mut self, key: &Key) -> bool {
        if self.geometry.contains_key(key) {
            return true;
        }
        if !self.pending.contains(key)
            && !self.missing.contains(key)
            && self.request.try_send(key.clone()).is_ok()
        {
            self.pending.insert(key.clone());
        }
        false
    }
    fn fallback(&self, key: &Key) -> Option<Key> {
        key.substitute(|candidate| self.geometry.get(candidate).map(|m| m.last_drawn))
    }
    // Collect after the frame's draw list is known. A long stay on the
    // tactical map must not evict the entire 3D scene, even on the return frame.
    fn retire_unused(&mut self, tactical: bool) {
        if tactical || !self.serial.is_multiple_of(120) {
            return;
        }
        let cold: Vec<_> = self
            .geometry
            .iter()
            .filter(|(key, model)| {
                self.serial - model.last_used >= 300
                    && !matches!(key, Key::Cube | Key::Plane | Key::Terrain | Key::Model(_, 0))
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in cold {
            // After a long pan or a workshop visit, keep a small silhouette
            // until the desired detail streams back. Do not warm unseen assets.
            if let Key::Model(name, _) = &key {
                let base = Key::model(name, 0);
                if !self.ready(&base) && !self.missing.contains(&base) {
                    continue;
                }
            }
            self.geometry.remove(&key);
        }
    }
    // Animation must use the node hierarchy of the mesh we actually draw.
    pub(super) fn mounted(&mut self, name: &str, lod: u8) -> (Key, u8) {
        let key = Key::model(name, lod);
        if !self.ready(&key)
            && let Some(other @ Key::Model(_, actual)) = self.fallback(&key)
        {
            return (other, actual);
        }
        (key, lod)
    }
    pub fn draw(&mut self, k: &Key, world: Mat4, tint: Vec3, kind: f32, alpha: f32) {
        self.articulate(k, world, tint, Vec4::new(kind, alpha, 0., 0.), |n| n.local);
    }
    pub fn articulate(
        &mut self,
        key: &Key,
        world: Mat4,
        tint: Vec3,
        flags: Vec4,
        mut pose: impl FnMut(&Node) -> Mat4,
    ) -> bool {
        let alternate;
        let key = if self.ready(key) {
            key
        } else if let Some(resident) = self.fallback(key) {
            alternate = resident;
            &alternate
        } else {
            self.incomplete |= matches!(key, Key::Model(..)) && !self.missing.contains(key);
            return false;
        };
        let m = self.geometry.get_mut(key).unwrap();
        m.last_drawn = self.serial;
        m.last_used = self.serial;
        let alpha = (flags.y < 0.999 || (2.5..5.5).contains(&flags.x)) as usize;
        let root = world * m.origin;
        for i in 0..m.parts.len() {
            let p = m.parts[i].node.parent.map_or(root, |j| m.parts[j].pose);
            let batch = &mut m.parts[i];
            batch.pose = p * pose(&batch.node);
            if !batch.node.range.is_empty() && batch.pose != Mat4::ZERO {
                batch.jobs[alpha].push(Instance {
                    world: batch.pose,
                    tint: tint.extend(1.),
                    flags,
                });
            }
        }
        true
    }
    #[cfg(test)]
    pub(super) fn scene_size(&self) -> [u32; 2] {
        self.screen.wh
    }

    #[cfg(test)]
    pub(super) fn read_scene(&self) -> Vec<u8> {
        read_rgba(&self.rs, self.screen.image.texture())
    }

    pub fn render(&mut self, wh: [u32; 2], scene: Scene) -> egui::TextureId {
        let tactical = scene.quality.w > 1.5;
        self.retire_unused(tactical);
        let d = &self.rs.device;
        let queue = &self.rs.queue;
        let wh = wh.map(|v| v.clamp(1, d.limits().max_texture_dimension_2d));
        if self.screen.wh != wh {
            self.screen = Target::allocate(&self.rs, wh, Some(self.screen.id))
        }
        queue.write_buffer(&self.programs.constants, 0, bytemuck::bytes_of(&scene));
        self.list.clear();
        for model in self.geometry.values_mut() {
            if model.last_used != self.serial {
                continue;
            }
            for p in &mut model.parts {
                for layer in 0..2 {
                    let offset = self.list.len() as u32;
                    self.list.append(&mut p.jobs[layer]);
                    p.spans[layer] = offset..self.list.len() as u32;
                }
            }
        }
        let bytes = bytemuck::cast_slice(&self.list);
        let count = self.list.len();
        let total = count + self.tracks.as_ref().map_or(0, |t| t.extra);
        let extra = count as u32..total as u32;
        if self.instances.size() < (total * size_of::<Instance>()) as u64 {
            if let Some(t) = &mut self.tracks {
                t.invalidate()
            }
            self.instances = instances(d, total.next_power_of_two());
        }
        if !bytes.is_empty() {
            queue.write_buffer(&self.instances, 0, bytes)
        }
        let mut encoder = d.create_command_encoder(&CommandEncoderDescriptor { label: Some("scene") });
        let measure = self
            .timer
            .as_mut()
            .is_some_and(|timer| timer.start(d, !self.land.is_empty()));
        let mut query = self.timer.as_ref().filter(|_| measure).map(|t| &t.query);
        let end = query;
        if !extra.is_empty()
            && let Some(tracks) = &mut self.tracks
        {
            tracks.dispatch(d, queue, &mut encoder, &self.instances, count, query.take());
        }
        let cubes = self.geometry.get(&Key::Cube);
        let depth = |view, store| RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(Operations {
                load: LoadOp::Clear(1.),
                store,
            }),
            stencil_ops: None,
        };
        for layer in 0..(scene.quality.z as usize).min(2) {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("dynamic sun"),
                timestamp_writes: query.take().map(|query_set| RenderPassTimestampWrites {
                    query_set,
                    beginning_of_pass_write_index: Some(0),
                    end_of_pass_write_index: None,
                }),
                color_attachments: &[],
                depth_stencil_attachment: Some(depth(&self.textures.depth[layer], StoreOp::Store)),
                ..Default::default()
            });
            pass.set_pipeline(&self.programs.suns[layer]);
            pass.set_bind_group(0, &self.programs.camera, &[]);
            pass.set_vertex_buffer(1, self.instances.slice(..));
            if let Some(cubes) = cubes {
                cubes.issue_links(&mut pass, &extra)
            }
            for (key, m) in &self.geometry {
                if m.last_used == self.serial && !matches!(key, Key::Plane | Key::Terrain) {
                    m.issue(&mut pass, 0)
                }
            }
        }
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("world"),
                timestamp_writes: end.map(|query_set| RenderPassTimestampWrites {
                    query_set,
                    beginning_of_pass_write_index: query.map(|_| 0),
                    end_of_pass_write_index: Some(1),
                }),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &self.screen.image,
                    resolve_target: None,
                    depth_slice: None,
                    ops: Operations {
                        load: LoadOp::Clear(if scene.quality.w == 1. {
                            Color::TRANSPARENT
                        } else if tactical {
                            // The tactical overview shares its margin with the legend.
                            Color {
                                r: 17. / 255.,
                                g: 20. / 255.,
                                b: 22. / 255.,
                                a: 1.,
                            }
                        } else {
                            Color {
                                r: 0.018,
                                g: 0.057,
                                b: 0.124,
                                a: 1.,
                            }
                        }),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(depth(&self.screen.depth, StoreOp::Discard)),
                ..Default::default()
            });
            pass.set_pipeline(&self.programs.opaque);
            pass.set_bind_group(0, &self.programs.camera, &[]);
            pass.set_bind_group(1, &self.textures.group, &[]);
            pass.set_vertex_buffer(1, self.instances.slice(..));
            for (key, m) in &self.geometry {
                if m.last_used != self.serial {
                    continue;
                }
                if matches!(key, Key::Terrain) {
                    m.issue_land(&mut pass, &self.land)
                } else {
                    m.issue(&mut pass, 0)
                }
            }
            if let Some(cubes) = cubes {
                cubes.issue_links(&mut pass, &extra)
            }
            pass.set_pipeline(&self.programs.alpha);
            for m in self.geometry.values().filter(|m| m.last_used == self.serial) {
                m.issue(&mut pass, 1)
            }
        }
        if measure && let Some(t) = &mut self.timer {
            t.resolve(&mut encoder)
        }
        queue.submit([encoder.finish()]);
        self.screen.id
    }
}

#[test]
fn map_and_long_pan_keep_the_base_visible_on_the_first_frame() {
    let _lock = super::GRAPHICS_TEST.lock().unwrap();
    let Some(rs) = super::headless() else {
        eprintln!("No offscreen adapter for map transitions");
        return;
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets");
    let q = Quality::level(0);
    let mut scene = super::Renderer::new(&rs, &root, q);
    let g = &mut scene.gpu;
    let detail = Key::model("center", 1);
    let base = Key::model("center", 0);
    let settle = |g: &mut Gpu| {
        let start = Instant::now();
        while !g.pending.is_empty() {
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(5));
            g.begin(q, None, &[]);
        }
        assert!(g.error.is_none(), "{:?}", g.error);
    };
    g.ready(&detail);
    settle(g);
    assert!(g.geometry.contains_key(&detail));
    // Stay on the tactical map for several cleanup intervals.
    for _ in 0..480 {
        g.begin(q, None, &[]);
        g.retire_unused(true);
    }
    assert!(g.geometry.contains_key(&detail));
    assert!(!g.geometry.contains_key(&base));
    // A long absence from this area releases the heavy mesh. The replacement
    // must arrive first, never leaving a frame without a building.
    for _ in 0..120 {
        g.begin(q, None, &[]);
        g.retire_unused(false);
    }
    assert!(g.geometry.contains_key(&detail));
    settle(g);
    for _ in 0..480 {
        g.begin(q, None, &[]);
        g.retire_unused(false);
    }
    assert!(!g.geometry.contains_key(&detail));
    assert!(g.geometry.contains_key(&base));
    g.draw(&detail, Mat4::IDENTITY, Vec3::ONE, 0., 1.);
    assert_eq!(g.geometry[&base].last_drawn, g.serial);
    assert!(!g.incomplete && g.pending.contains(&detail));
}

#[cfg(test)]
pub(crate) fn read_rgba(rs: &RenderState, texture: &Texture) -> Vec<u8> {
    let device = &rs.device;
    let (w, h) = (texture.width(), texture.height());
    let stride = (w * 4).div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT) * COPY_BYTES_PER_ROW_ALIGNMENT;
    let read = device.create_buffer(&BufferDescriptor {
        label: Some("scene test"),
        size: u64::from(stride) * u64::from(h),
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        TexelCopyBufferInfo {
            buffer: &read,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: None,
            },
        },
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    rs.queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    read.slice(..)
        .map_async(MapMode::Read, move |ok| tx.send(ok).unwrap());
    device.poll(PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let data = read.slice(..).get_mapped_range().unwrap();
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for row in data.chunks_exact(stride as usize) {
        out.extend_from_slice(&row[..(w * 4) as usize]);
    }
    drop(data);
    read.unmap();

    match texture.format() {
        TextureFormat::Bgra8Unorm | TextureFormat::Bgra8UnormSrgb => {
            for rgba in out.chunks_exact_mut(4) {
                rgba.swap(0, 2);
            }
        }
        TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb => {}
        other => panic!("expected a four-channel display texture, got {other:?}"),
    }
    out
}
