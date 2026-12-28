pub mod camera;
mod depot;
mod effects;
pub(crate) use effects::visible_caliber;
mod field;
pub mod frame;
mod freight;
mod gpu;
#[cfg(all(test, debug_assertions))]
pub(crate) use gpu::read_rgba;
mod layout;
mod material;
mod mesh;
mod motion;
mod pipeline;
mod prints;
mod quarry;
#[cfg(test)]
mod regression;

// The application uses one graphics device. Keep device creation and
// teardown separate in headless tests, even with multiple test threads.
#[cfg(test)]
pub(crate) static GRAPHICS_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());
mod levels;
mod salvage;
mod shaft;
mod terrain;
mod textures;
#[cfg(all(test, debug_assertions))]
pub(crate) use textures::DEPTH;
mod timing;
mod tracks;
mod trolley;
mod workshop;
pub use field::Display;
pub(crate) use salvage::has_load;

use crate::profile::Quality;
use egui::TextureId;
use egui_wgpu::RenderState;
use glam::{Mat4, Vec3, Vec4};
use mesh::Key;
use motion::Rigs;
use pipeline::Scene;
use std::path::Path;
use w22_protocol::catalog::Part;

#[cfg(test)]
fn headless() -> Option<RenderState> {
    use egui_wgpu::{RendererOptions, WgpuSetup};
    let config = crate::window::graphics_config(WgpuSetup::without_display_handle());
    let instance = pollster::block_on(config.wgpu_setup.new_instance());
    pollster::block_on(RenderState::create(
        &config,
        &instance,
        None,
        RendererOptions::default(),
    ))
    .ok()
}

pub fn paint(side: usize) -> Vec3 {
    match side {
        0 => Vec3::new(0.048, 0.392, 0.965),
        1 => Vec3::new(0.724, 0.022, 0.042),
        2 => Vec3::new(0.043, 0.676, 0.357),
        _ => Vec3::new(0.942, 0.416, 0.046),
    }
}
pub type Warmup = std::thread::JoinHandle<Renderer>;

pub struct Renderer {
    gpu: gpu::Gpu,
    rigs: Rigs,
    pub(crate) waiting_units: std::collections::BTreeSet<w22_protocol::math::Id>,
    halls: [workshop::Hall; 4],
    payloads: effects::Payloads,
    barrage: effects::Barrage,
    salvage: salvage::Salvage,
    prints: prints::Prints,
}
fn camera(center: Vec3, direction: Vec3, up: Vec3, span: f32, aspect: f32, depth: f32) -> Mat4 {
    let y = span * 0.5;
    let x = aspect * y;
    glam::camera::rh::proj::directx::orthographic(-x, x, -y, y, 0.01, 2. * depth)
        * glam::camera::rh::view::look_at_mat4(center + direction * depth, center, up)
}
fn lights(at: Vec3, span: f32, q: Quality) -> (Mat4, Mat4) {
    let sun = Vec3::new(-0.52, 0.84, 0.34).normalize();
    let near = if q.shadows > 1 {
        (span * 0.69).min(96.)
    } else {
        span.min(118.)
    };
    let depth = span.clamp(8., 860.) + 40.;
    // Quantise only the light projection. The view and mouse coordinates
    // retain sub-pixel precision while slow pans stop moving the shadow grid.
    let radius = [1., 1024., 1536.][q.shadows as usize] * 0.5;
    let light = |width| {
        let mut projection = camera(at, sun, Vec3::Y, width, 1., depth);
        let origin = &mut projection.w_axis;
        origin.x = (origin.x * radius).round() / radius;
        origin.y = (origin.y * radius).round() / radius;
        projection
    };
    (light(near), light(span * 1.22))
}

impl Renderer {
    // Start shader compilation while players are in the room. Keep one
    // renderer per application and never touch the window from this worker.
    pub fn warm(rs: &RenderState, root: &Path, q: Quality) -> Option<Warmup> {
        let rs = rs.clone();
        let root = root.to_path_buf();
        std::thread::Builder::new()
            .name("scene-prepare".into())
            .spawn(move || Renderer::new(&rs, &root, q))
            .ok()
    }
    pub fn acquire(ready: &mut Option<Warmup>, rs: &RenderState, root: &Path, q: Quality) -> Self {
        ready
            .take()
            .and_then(|job| job.join().ok())
            .unwrap_or_else(|| Self::new(rs, root, q))
    }
    fn new(rs: &RenderState, root: &Path, q: Quality) -> Self {
        let rigs = Rigs::new();
        let gpu = gpu::Gpu::new(rs, root, rigs.book.clone(), q);
        Self {
            gpu,
            rigs,
            waiting_units: Default::default(),
            halls: Default::default(),
            payloads: Default::default(),
            barrage: Default::default(),
            salvage: Default::default(),
            prints: Default::default(),
        }
    }
    #[cfg(debug_assertions)]
    pub(crate) fn prime_view(&mut self, v: &w22_protocol::state::View) {
        self.salvage.sync(v);
        self.prints.sync(v, &mut self.rigs);
    }
    pub fn busy(&self) -> bool {
        self.gpu.busy()
    }
    pub fn preparing_preview(&self) -> bool {
        self.gpu.incomplete
    }
    pub fn take_gpu_time(&mut self) -> Option<f32> {
        self.gpu.time()
    }
    pub fn set_plan(&mut self, path: crate::adaptive::Path) {
        self.gpu.path = path
    }
    pub fn error(&self) -> Option<&str> {
        self.gpu.error.as_deref()
    }
    pub fn preview(
        &mut self,
        parts: &[Part],
        side: usize,
        q: Quality,
        wh: [u32; 2],
        yaw: f32,
        time: f32,
    ) -> Option<TextureId> {
        let q = self.gpu.quality(q);
        let rig = self.rigs.fit(parts)?;
        self.gpu.begin(q, None, &[]);
        let aspect = wh[0] as f32 / wh[1].max(1) as f32;
        let size = rig.bounds.size();
        // A slightly higher eye separates the near pair of raised
        // outriggers from the main bearing in a rotating preview.
        let battery = rig.stations.iter().any(|m| m.gun_index() == Some(1));
        let eye = Vec3::new(yaw.sin(), if battery { 1.19 } else { 0.645 }, yaw.cos()).normalize();
        let diagonal = size.x.hypot(size.z);
        let span = if battery {
            (diagonal * eye.y + size.y * eye.x.hypot(eye.z)).max(diagonal / aspect) * 1.07
        } else {
            (diagonal * 0.63 + size.y * 0.89).max(diagonal / aspect) * 1.13
        };
        let origin = rig.bounds.center();
        let view = camera(origin, eye, Vec3::Y, span, aspect, 80.);
        let (near, far) = lights(origin, span * aspect.max(1.) * 1.23, q);
        let ppm = wh[1] as f32 / span;
        // Keep the inspection bench stationary while the player turns the assembly.
        let half = 0.56 * size.x.hypot(size.z);
        let width = half.min(span * aspect * 0.47);
        let depth = half.min(((span * 0.465 - origin.y * eye.x.hypot(eye.z)) / eye.y).max(0.1 * span));
        let at = Vec3::new(origin.x, -0.002, origin.z);
        let floor = Mat4::from_translation(at)
            * Mat4::from_rotation_y(yaw)
            * Mat4::from_scale(Vec3::new(width, 1., depth));
        self.gpu.draw(&Key::Plane, floor, Vec3::ONE, 2., 1.);
        let flying = parts.contains(&Part::Jet);
        let pose = motion::Pose {
            time,
            thrust: 0.31,
            stroke: 0.63 * (time * 1.42).sin().powi(10),
            charge: 0.14 * (time * 1.32).sin().abs(),
            travel: time * 0.16,
            fold: 0.63 + 0.12 * (time * 0.7).sin(),
            guns: std::array::from_fn(|i| {
                let phase = time + i as f32 * 2.4;
                motion::GunPose {
                    turn: (phase * 0.50).sin() * 0.49,
                    pitch: 0.2 + 0.075 * phase.sin(),
                    ..Default::default()
                }
            }),
            ..Default::default()
        };
        motion::contact(
            &mut self.gpu,
            Mat4::from_translation(at + Vec3::Y * 0.003),
            size.x * 0.71,
            size.z * 0.71,
            0.68,
        );
        let lift = if flying {
            size.y * (0.14 + 0.034 * (time * 1.8).sin())
        } else {
            0.
        };
        let tier = self.gpu.model_tier(q, size.x.max(size.z) * ppm);
        motion::unit(
            &mut self.gpu,
            &self.rigs.book,
            &rig,
            Mat4::from_translation(Vec3::Y * lift),
            paint(side),
            tier,
            ppm,
            pose,
        );
        Some(self.gpu.render(
            wh,
            Scene {
                view,
                eye: eye.extend(time),
                light_near: near,
                light_far: far,
                quality: Vec4::new(q.materials as f32, q.lights as f32, q.shadows as f32, 1.),
                flash: Vec4::ZERO,
                volume: Vec4::ZERO,
            },
        ))
    }
}
