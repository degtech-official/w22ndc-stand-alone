use super::{
    gpu::Gpu,
    layout::{Catalog, Layout, Mount},
    mesh::Key,
};
use glam::{Mat4, Quat, Vec3, Vec4};
use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;
use w22_protocol::catalog::Part;
#[path = "stride.rs"]
mod stride;
pub struct Rigs {
    pub book: Arc<Catalog>,
    fitted: BTreeMap<Vec<Part>, Arc<Layout>>,
}
impl Rigs {
    pub fn new() -> Self {
        Self {
            book: Arc::new(Catalog::read()),
            fitted: BTreeMap::new(),
        }
    }
    pub fn fit(&mut self, parts: &[Part]) -> Option<Arc<Layout>> {
        if let Some(layout) = self.fitted.get(parts) {
            return Some(layout.clone());
        }
        let layout = Arc::new(self.book.assemble(parts)?);
        if self.fitted.len() >= 256 {
            self.fitted.clear()
        }
        self.fitted.insert(parts.to_owned(), layout.clone());
        Some(layout)
    }
}

#[derive(Default, Clone, Copy)]
pub struct Pose {
    pub turn: f32,
    pub pitch: f32,
    pub kick: f32,
    pub travel: f32,
    pub turning: f32,
    pub time: f32,
    pub scan: bool,
    pub handling: bool,
    pub fold: f32,
    pub thrust: f32,
    pub disabled: bool,
    pub charge: f32,
    pub stroke: f32,
    pub armed: bool,
    pub building: Option<f32>,
}

pub fn bar(g: &mut Gpu, a: Vec3, b: Vec3, width: f32, color: Vec3, alpha: f32, emit: bool) {
    let axis = b - a;
    if axis.length_squared() < 1e-8 {
        return;
    }
    let matrix = Mat4::from_scale_rotation_translation(
        Vec3::new(axis.length(), width, width),
        Quat::from_rotation_arc(Vec3::X, axis.normalize()),
        0.5 * (a + b),
    );
    g.draw(&Key::Cube, matrix, color, if emit { 5. } else { 6. }, alpha);
}
pub fn spot(g: &mut Gpu, world: Mat4, radii: [f32; 2], color: Vec3, intensity: f32) {
    let m = world * Mat4::from_scale(Vec3::new(radii[0], 1., radii[1]));
    g.draw(&Key::Plane, m, color, 4., intensity);
}
pub fn contact(g: &mut Gpu, world: Mat4, x: f32, z: f32, alpha: f32) {
    g.draw(
        &Key::Plane,
        world * Mat4::from_scale(Vec3::new(x, 1., z)),
        Vec3::ONE,
        3.,
        alpha,
    );
}

fn travel(pose: &Pose, mount: &Mount) -> f32 {
    (pose.travel - pose.turning * mount.at[2]) / mount.scale
}

struct Belt {
    a: f32,
    radius: f32,
    half: f32,
    mid: f32,
    width: f32,
    count: usize,
}
impl Belt {
    fn new([x, y, z]: [f32; 3], name: &str) -> Self {
        let a = (x - y) * 0.5;
        let r = y * 0.524 / 1.10;
        Self {
            a,
            radius: r,
            half: 2. * a + PI * r,
            mid: 0.5 * y,
            width: z,
            count: if name.ends_with("large") {
                58
            } else if name.ends_with("medium") {
                84
            } else {
                64
            },
        }
    }
    fn link(&self, distance: f32) -> Mat4 {
        let r = self.radius;
        let n = (distance / self.half).floor();
        let d = distance - n * self.half;
        let sign = if (n as i32) & 1 == 0 { 1. } else { -1. };
        let angle = ((d - 2. * self.a) / r).max(0.);
        let (s, c) = angle.sin_cos();
        let x = if d <= 2. * self.a {
            d - self.a
        } else {
            self.a + r * s
        };
        Mat4::from_cols(
            Vec4::new(sign * c, -sign * s, 0., 0.),
            Vec4::new(sign * s, sign * c, 0., 0.),
            Vec4::Z,
            Vec4::new(sign * x, self.mid + r * sign * c, 0., 1.),
        )
    }
    fn draw(&self, g: &mut Gpu, base: Mat4, d: f32, fine: bool) {
        let d = d.rem_euclid(2. * self.half);
        if g.links(super::tracks::Loop {
            base,
            dims: [self.a, self.radius, self.half, self.mid],
            motion: [self.width, d],
            first: 0,
            count: self.count as u32,
            fine: fine as u32,
            reserved: [0; 3],
        }) {
            return;
        }
        let pitch = 2. * self.half / self.count as f32;
        let depth = (self.mid - self.radius) * 2.;
        let pad = Mat4::from_scale(Vec3::new(pitch * 0.89, depth, self.width));
        let grip = Mat4::from_translation(Vec3::Y * depth * 0.42)
            * Mat4::from_scale(Vec3::new(pitch * 0.45, depth * 0.28, self.width * 0.74));
        for n in 0..self.count {
            let transform = base * self.link(d + (n as f32 + 0.5) * pitch);
            let tint = if n % 14 == 1 {
                Vec3::new(0.31, 0.158, 0.064)
            } else if n % 2 == 1 {
                Vec3::new(0.051, 0.061, 0.084)
            } else {
                Vec3::new(0.033, 0.044, 0.058)
            };
            g.draw(&Key::Cube, transform * pad, tint, 6., 1.);
            if fine {
                g.draw(
                    &Key::Cube,
                    transform * grip,
                    Vec3::new(0.021, 0.033, 0.040),
                    6.,
                    1.,
                )
            }
        }
    }
}

fn elbow(node: &str, arm: usize, pose: Pose) -> Mat4 {
    let t = (pose.time * 0.58 + arm as f32 * 0.17).fract();
    let fold = pose.fold;
    let reach = if pose.handling {
        (1. - (TAU * t).cos()) * 0.5
    } else {
        0.
    };
    let load = if pose.handling {
        (PI * ((t - 0.06) / 0.83).clamp(0., 1.)).sin().powi(2)
    } else {
        0.
    };
    match node {
        "Link 1" => {
            Mat4::from_rotation_y(if arm == 0 { -0.12 * reach } else { 0.12 * reach })
                * Mat4::from_rotation_z(0.26 * fold - 0.24 * reach)
        }
        "Link 2" => Mat4::from_rotation_z(-0.66 * fold + 0.18 * load),
        "Link 3" => Mat4::from_rotation_z(0.21 * fold - 0.49 * reach),
        "Wrist" => Mat4::from_rotation_z(0.19 * fold + 0.16 * load - 0.09 * reach),
        _ if node.starts_with("Finger ") => {
            let closure = if pose.handling {
                ((t - 0.42) * 12.).clamp(0., 1.) * ((0.90 - t) * 12.).clamp(0., 1.)
            } else {
                0.15 * fold
            };
            let n = node.as_bytes();
            if n.len() != 10 {
                return Mat4::IDENTITY;
            }
            let angle = (n[7] as f32 - 49.) * TAU / 3.;
            let axis = Vec3::new(-0.173 * angle.sin(), -0.985 * angle.sin(), angle.cos()).normalize();
            let flex = match n[9] {
                b'1' => -0.41,
                b'2' => 0.19,
                _ => 0.4,
            };
            Mat4::from_axis_angle(axis, flex * closure)
        }
        _ => Mat4::IDENTITY,
    }
}

fn cradle(key: &str, pose: Pose, radius: f32) -> Mat4 {
    let (x, y, rest, low, high) = match key {
        "gun-precision" => (0.338, 0.509, 0., -0.34, 1.15),
        "art" => (0.467, 0.621, 0.23, -0.06, 1.12),
        "anti-air" => (0.091, 0.145, 0.36, 0., 1.42),
        _ => return Mat4::from_translation(Vec3::X * pose.kick * radius),
    };
    let pitch = pose.pitch.clamp(low, high);
    let pivot = Vec3::new(x, y, 0.);
    let kick = Vec3::new(pitch.cos(), -pitch.sin(), 0.) * radius * 0.63 * pose.kick;
    Mat4::from_translation(pivot + kick)
        * Mat4::from_rotation_z(rest - pitch)
        * Mat4::from_translation(-pivot)
}
fn raises(node: &str) -> bool {
    matches!(
        node,
        "Elevation"
            | "Receiver"
            | "Collimator"
            | "Elevation cradle"
            | "Port optic"
            | "Starboard optic"
            | "Magnetic chamber"
            | "Petal shroud"
            | "Discharge"
    )
}
fn actuator(k: &str, node: &str, pose: Pose) -> Mat4 {
    if pose.disabled {
        return Mat4::IDENTITY;
    }
    let t = pose.time;
    let spin = Mat4::from_rotation_y(1.34 * t + pose.charge.powi(2) * 38.);
    let around = |axis: Vec3, angle: f32| {
        Mat4::from_translation(axis) * Mat4::from_rotation_y(angle) * Mat4::from_translation(-axis)
    };
    match (k, node) {
        // The entire press is mounted upside down. Only the piston travels,
        // with the die and radial supports left bolted to the belly.
        ("press", "Impact ram") => Mat4::from_translation(Vec3::Y * (0.351 * pose.stroke)),
        ("rotor", "Rim" | "Spokes") | ("bearing", "Inner bearing" | "Load race") => spin,
        ("regulator", "Valve") => Mat4::from_rotation_y(0.26 * (t * 2.7).sin() + pose.charge * 1.35),
        ("tool", "Swivel" | "Inductor" | "Left jaw" | "Right jaw") => {
            let active = if pose.handling { 1. } else { 0.12 };
            let swivel = around(Vec3::new(-0.057, 0., 0.), active * 0.19 * (t * 3.2).sin());
            let side = match node {
                "Left jaw" => -1.,
                "Right jaw" => 1.,
                _ => return swivel,
            };
            let closure = (0.5 - 0.5 * (t * TAU).cos()) * active;
            swivel * around(Vec3::new(0.025, 0.168, 0.089 * side), 0.29 * side * closure)
        }
        ("contact", "Contacts") if pose.armed => {
            Mat4::from_translation(Vec3::Y * (0.011 + 0.006 * (24. * t).sin()))
        }
        _ => Mat4::IDENTITY,
    }
}
const NORMAL: Vec4 = Vec4::new(0., 1., 0., 0.);

pub fn unit(
    g: &mut Gpu,
    book: &Catalog,
    rig: &Layout,
    world: Mat4,
    tint: Vec3,
    lod: u8,
    ppm: f32,
    pose: Pose,
) -> Option<Vec3> {
    let mut arm = 0usize;
    let mut muzzle = None;
    if rig.walker {
        stride::animate(g, world, tint, lod > 0 && ppm > 105., &pose);
    }
    for brace in &rig.posts {
        let at = |p| world.transform_point3(p);
        bar(
            g,
            at(brace.from),
            at(brace.to),
            brace.size,
            Vec3::new(0.237, 0.273, 0.305),
            1.,
            false,
        );
    }
    for (i, p) in rig.stations.iter().enumerate() {
        if p.slot != "frame"
            && pose
                .building
                .is_some_and(|t| (i + 1) as f32 > 1. + rig.stations.len() as f32 * t)
        {
            continue;
        }
        let k = p.key.as_str();
        let asset = Key::model(k, lod);
        if let Some(i) = p.f {
            g.draw(&Key::Support(i, lod > 0), world, tint, 0., 1.);
        }
        let mut matrix = world * p.matrix();
        if p.slot == "turret"
            && let Some(gun) = book.weapons.get(k)
        {
            let base = world * p.turret(pose.turn, gun.pivot);
            let pitched = matches!(k, "gun-precision" | "anti-air" | "art") && lod > 0;
            let shift = if pitched {
                cradle(k, pose, gun.radius)
            } else {
                Mat4::from_translation(Vec3::X * pose.kick * gun.radius)
            };
            let at = base * shift;
            muzzle = Some(at.transform_point3(gun.muzzle.into()));
            g.articulate(&asset, if pitched { base } else { at }, tint, NORMAL, |n| {
                if pitched && raises(&n.name) {
                    shift * n.local
                } else {
                    n.local
                }
            });
        } else if p.slot.starts_with("running-") {
            let dims = book.envelopes[k];
            let tread = Belt::new(dims, k);
            let travel = travel(&pose, p);
            if lod > 0 && ppm * p.scale * dims[1] > 14. {
                if lod == 1 {
                    matrix *= Mat4::from_translation(Vec3::Y * (0.094 * tread.mid))
                        * Mat4::from_scale(Vec3::new(0.975, 0.906, 1.));
                }
                g.articulate(&asset, matrix, tint, NORMAL, |n| {
                    if n.name == "Shoes" { Mat4::ZERO } else { n.local }
                });
                tread.draw(g, world * p.matrix(), travel, lod == 2);
            } else {
                let flags = Vec4::new(0., 1., travel, 1. / tread.mid);
                g.articulate(&asset, matrix, tint, flags, |n| n.local);
            }
        } else if k == "manipulator" {
            g.articulate(&asset, matrix, tint, NORMAL, |n| {
                n.local * elbow(&n.name, arm, pose)
            });
            arm += 1;
        } else if k == "jet" {
            g.articulate(&asset, matrix, tint, NORMAL, |n| {
                if n.name.starts_with("Spiral") && !pose.disabled {
                    n.local * Mat4::from_rotation_x(pose.time * 10.4)
                } else {
                    n.local
                }
            });
            if !pose.disabled {
                let power = 0.43 + pose.thrust * 0.68 + 0.086 * (pose.time * 22.).sin();
                let nozzle = matrix * Mat4::from_translation(Vec3::new(0.291, 0.1945, 0.));
                let plume = nozzle * Mat4::from_translation(Vec3::X * (0.096 * power));
                let color = Vec3::new(0.36, 0.862, 1.);
                spot(g, plume, [0.29 * power, 0.145], color, 0.93);
                spot(
                    g,
                    plume * Mat4::from_rotation_x(PI * 0.5),
                    [0.29 * power, 0.145],
                    color,
                    0.82,
                );
                spot(
                    g,
                    nozzle * Mat4::from_rotation_z(PI * 0.5),
                    [0.112, 0.112],
                    Vec3::ONE,
                    0.87,
                );
            }
        } else if matches!(
            k,
            "press" | "rotor" | "bearing" | "regulator" | "tool" | "contact"
        ) {
            g.articulate(&asset, matrix, tint, NORMAL, |n| {
                actuator(k, &n.name, pose) * n.local
            });
        } else {
            if k == "locator" && !pose.disabled {
                let angle = if pose.scan {
                    (pose.time * 3.5).sin() * 1.32
                } else {
                    (pose.time * 0.94).sin() * 0.59
                };
                matrix *= Mat4::from_rotation_y(angle);
            }
            g.draw(&asset, matrix, tint, 0., 1.);
        }
    }
    muzzle
}

#[derive(Default)]
pub struct Hall {
    pub hoist: f32,
    pub transfer: f32,
    pub roof: f32,
}
impl Hall {
    pub fn draw(
        &mut self,
        g: &mut Gpu,
        world: Mat4,
        tint: Vec3,
        lod: u8,
        active: &[bool],
        time: f32,
        dt: f32,
        opened: bool,
    ) {
        let n = active.len().clamp(1, 5);
        let id = if n == 1 {
            "workshop".into()
        } else {
            format!("workshop-{n}")
        };
        let cycle = time * 0.225;
        let f = cycle.fract();
        let mut busy = [0f32; 5];
        let mut count = 0;
        for (i, &on) in active.iter().take(5).enumerate() {
            if on {
                busy[count] = 6.4 * i as f32 - 3.2 * (n - 1) as f32;
                count += 1;
            }
        }
        let z = busy[cycle as usize % count.max(1)];
        self.hoist += (z - self.hoist) * (1. - (-dt * 3.1).exp());
        self.transfer += (z - self.transfer) * (1. - (-dt * 1.75).exp());
        self.roof += (opened as u8 as f32 - self.roof) * (1. - (-dt * 10.).exp());
        let push = if count == 0 {
            0.
        } else {
            (0.5 - 0.5 * (TAU * f).cos()) * 7.75
        };
        g.articulate(&Key::model(&id, lod), world, tint, NORMAL, |node| {
            let shift = match node.name.as_str() {
                "Gantry" => Vec3::X * (-4.65 + push),
                "Hoist" => Vec3::new(
                    0.,
                    if count == 0 {
                        0.
                    } else {
                        -0.57 * (TAU * f).cos().powi(8)
                    },
                    self.hoist,
                ),
                "Transfer" => Vec3::Z * self.transfer,
                "Roof" if self.roof > 0.95 => return Mat4::ZERO,
                "Roof" => Vec3::Y * (self.roof * 1.58),
                _ => Vec3::ZERO,
            };
            Mat4::from_translation(shift) * node.local
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opposite_sides_are_driven_in_reverse_at_a_pivot() {
        let catalog = Catalog::read();
        let rig = catalog.assemble(&w22_protocol::catalog::STARTER).unwrap();
        let t: Vec<_> = rig
            .stations
            .iter()
            .filter(|p| p.slot.starts_with("running-"))
            .collect();
        assert_eq!(t.len(), 2);
        let mut pose = Pose {
            turning: PI,
            ..Default::default()
        };
        let left = travel(&pose, t[0]);
        let right = travel(&pose, t[1]);
        assert!(left * right < 0. && (left + right).abs() < 0.0001);
        pose.turning = 0.;
        pose.travel = 3.;
        assert!((travel(&pose, t[0]) * t[0].scale - 3.).abs() < 0.0001);
        let b = Belt::new(catalog.envelopes[&t[0].key], &t[0].key);
        for at in [-25., -0.3082, 0., b.half, 4.] {
            assert!(b.link(at).abs_diff_eq(b.link(at + 2. * b.half), 0.00001))
        }
    }
}

#[cfg(test)]
mod gpu_sanity {
    use super::super::{
        pipeline::Instance,
        tracks::{Loop, Tracks},
    };
    use super::*;
    use wgpu::{BufferDescriptor, BufferUsages};
    #[test]
    fn vertex_stream_matches_cpu_for_negative_travel_and_detailed_grips() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let Ok(adapter) =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        else {
            eprintln!("No hardware adapter, skipped device-only test");
            return;
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let mut work = Tracks::new(&device).expect("compute pipeline");
        let mut expected = vec![];
        for (j, d) in [-12.5f32, -0.01, 0.12, 3.98, 15.2].into_iter().enumerate() {
            let belt = Belt::new([2.84, 1.10, 0.74], "left-medium");
            let base =
                Mat4::from_rotation_translation(Quat::from_rotation_y(0.65), Vec3::new(0.92, 0.83, -5.24));
            let offset = d.rem_euclid(2. * belt.half);
            let fine = j % 2 == 0;
            assert!(work.add(Loop {
                base,
                dims: [belt.a, belt.radius, belt.half, belt.mid],
                motion: [belt.width, offset],
                first: 0,
                count: belt.count as u32,
                fine: fine as u32,
                reserved: [0; 3]
            }));
            let pitch = 2. * belt.half / belt.count as f32;
            let depth = (belt.mid - belt.radius) * 2.;
            for i in 0..belt.count {
                let link = base * belt.link(offset + (i as f32 + 0.5) * pitch);
                expected.push(link * Mat4::from_scale(Vec3::new(pitch * 0.89, depth, belt.width)));
                if fine {
                    expected.push(
                        link * Mat4::from_translation(Vec3::Y * depth * 0.42)
                            * Mat4::from_scale(Vec3::new(pitch * 0.45, depth * 0.28, belt.width * 0.74)),
                    )
                }
            }
        }
        let start = 41usize;
        assert_eq!(expected.len(), work.extra);
        let size = ((work.extra + start) * size_of::<Instance>()) as u64;
        let alloc = |usage| {
            device.create_buffer(&BufferDescriptor {
                label: None,
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let out = alloc(BufferUsages::STORAGE | BufferUsages::COPY_SRC);
        let read = alloc(BufferUsages::MAP_READ | BufferUsages::COPY_DST);
        let mut encoder = device.create_command_encoder(&Default::default());
        work.dispatch(&device, &queue, &mut encoder, &out, start, None);
        encoder.copy_buffer_to_buffer(&out, 0, &read, 0, size);
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        read.slice(..)
            .map_async(wgpu::MapMode::Read, move |ok| tx.send(ok).unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let bytes = read.slice(..).get_mapped_range().unwrap();
        let mut largest = 0.0f32;
        for (pos, truth) in expected.iter().enumerate() {
            let n = (start + pos) * size_of::<Instance>();
            let sample = bytemuck::pod_read_unaligned::<Instance>(&bytes[n..n + size_of::<Instance>()]);
            for (a, b) in sample
                .world
                .to_cols_array()
                .into_iter()
                .zip(truth.to_cols_array())
            {
                assert!((a - b).abs() < 0.00005, "link {pos} got {a} expected {b}");
                largest = largest.max((a - b).abs())
            }
            assert_eq!(sample.flags, Vec4::new(6., 1., 0., 0.));
        }
        eprintln!(
            "{:?} links={} max error={largest}",
            adapter.get_info().backend,
            expected.len()
        );
    }
}
