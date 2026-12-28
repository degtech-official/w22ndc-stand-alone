//! All flights and hand-offs come from the owner's workshop projection.
//! Keep only enough local history to interpolate across an input window.
use super::{
    Key,
    camera::Camera,
    field,
    freight::Freight as Bed,
    gpu::Gpu,
    layout::Hold,
    mesh::bogie::Frame,
    motion::{self, Rigs},
    paint,
    trolley::{self, Tow, pin, shaft},
};
use glam::{Mat4, Quat, Vec3, Vec4};
use w22_protocol::{
    catalog::{Part, STARTER},
    math::{BATCH, Id},
    state::{Body, Flight, Freight, PER_LINE, Reception, Trailer, View},
};

#[derive(Clone, Copy)]
struct Cart {
    serial: Id,
    trailer: Trailer,
    tires: trolley::Pose,
    previous: Option<Trailer>,
}

struct Run {
    flight: Flight,
    source: Body,
    parts: Vec<Part>,
    cart: Option<Cart>,
}

#[derive(Default)]
pub(super) struct Depot {
    parked: Vec<Cart>,
    trips: Vec<Run>,
}

impl Depot {
    pub fn reset(&mut self) {
        self.parked.clear();
        self.trips.clear();
    }
    pub fn sync(&mut self, v: &View, wheels: &trolley::Trolleys) {
        if v.center.hp <= 0 {
            self.reset();
            return;
        }
        let board = &v.reception;
        let mut batch = None;
        let mut previous = None;
        let mut index = 0;
        // A wheel keeps its last steering angle after a tractor leaves.
        self.parked
            .retain(|c| board.parked.iter().any(|w| w.item.id == c.serial));
        for w in &board.parked {
            if batch != Some(w.owner.ticket) {
                index = 0;
                previous = None;
                batch = Some(w.owner.ticket);
            }
            if let Some(cart) = self.parked.iter_mut().find(|c| c.serial == w.item.id) {
                cart.previous = previous;
            } else {
                self.parked.push(Cart {
                    serial: w.item.id,
                    trailer: w.cart,
                    tires: wheels.snapshot(w.owner.source, index),
                    previous,
                });
            }
            previous = Some(w.cart);
            index += 1;
        }
        self.trips.retain(|d| {
            (d.flight.carrying() && v.tick <= d.flight.arrival + 2 * BATCH)
                || board
                    .flights
                    .iter()
                    .any(|f| f.carrier == d.flight.carrier && f.started == d.flight.started)
        });
        for f in &board.flights {
            if let Some(d) = self
                .trips
                .iter_mut()
                .find(|d| f.carrier == d.flight.carrier && f.started == d.flight.started)
            {
                if f.carrying() && !d.flight.carrying() {
                    d.flight.clone_from(f);
                }
                continue;
            }
            let cart = self
                .parked
                .iter()
                .copied()
                .find(|w| w.serial == f.cart_id)
                .or_else(|| {
                    (f.kind == Freight::Cart)
                        .then(|| {
                            f.items.first().map(|k| Cart {
                                serial: k.id,
                                trailer: Trailer {
                                    kind: k.kind,
                                    at: f.at,
                                    heading: f.heading,
                                },
                                tires: trolley::standing(),
                                previous: None,
                            })
                        })
                        .flatten()
                });
            let unit = v.unit(f.owner.source);
            let mut source = unit.map_or(v.center, |u| u.body);
            source.at = f.at;
            source.heading = f.heading;
            let parts = if cart.is_some() {
                vec![]
            } else {
                unit.map_or_else(|| STARTER.to_vec(), |u| u.parts.iter().map(|p| p.kind).collect())
            };
            self.trips.push(Run {
                flight: f.clone(),
                source,
                parts,
                cart,
            });
        }
    }

    pub fn draw(
        &self,
        g: &mut Gpu,
        cam: &Camera,
        v: &View,
        tick: f32,
        lod: u8,
        rigs: &mut Rigs,
        reduced: bool,
    ) {
        if v.center.hp <= 0 || cam.scale < 0.004 {
            return;
        }
        let tow = Tow {
            body: v.center,
            world: Mat4::IDENTITY,
            anchor: Vec3::ZERO,
            tier: lod,
            tick,
            reduced,
        };
        for c in &self.parked {
            if cam.contains(c.trailer.at, 7000) {
                trolley::parked(g, cam, tow, c.trailer, c.previous, c.tires, None);
            }
        }
        let sy = v.shop.sy as f32;
        let hall_y = cam.world(v.shop.hall.at, 100.).y;
        let rotation = Quat::from_rotation_y(sy * std::f32::consts::FRAC_PI_2);
        let tint = paint(v.center.paint);
        for id in 0..v.shop.lanes.len() * PER_LINE {
            let at = Reception::pad(&v.shop, id);
            let mut pad = cam.world(at, 0.);
            pad.y = hall_y + 6.754;
            let home = Mat4::from_rotation_translation(rotation, pad);
            let Some(run) = self.trips.iter().find(|d| {
                d.flight.carrier == id && tick >= d.flight.started as f32 && tick < d.flight.arrival as f32
            }) else {
                if cam.contains(at, 5200) {
                    aircraft(g, home, tint, lod, tick, id, 0., reduced);
                }
                continue;
            };
            let f = &run.flight;
            let mid = at.offset((f.at.x - at.x) / 2, (f.at.y - at.y) / 2);
            if !cam.contains(mid, at.dist(f.at) / 2 + 13000) {
                continue;
            }
            let pallet = Payload::prepare(run, cam, rigs);
            let lift = Course::new(home, &pallet, id);
            let pose = lift.pose(f, tick);
            aircraft(g, pose.vehicle, tint, lod, tick, id, pose.rotors, reduced);
            if pose.latch > 0. {
                spreader(g, pose, pallet.hooks, lod > 0 && cam.scale >= 0.024);
            }
            let ground = cam.world(f.at, 33.);
            let center = pose.vehicle.w_axis.truncate();
            let floor = cam.world(
                w22_protocol::math::pt((center.x * 1000.) as i64, (center.z * 1000.) as i64),
                35.,
            );
            motion::contact(g, Mat4::from_translation(floor), 3.18, 2.4, 0.31);
            if !f.carrying() {
                continue;
            }
            // On the first interpolated frame after pickup the vehicle is
            // already empty, so draw its actual load at its old sockets.
            let k = phase(tick, f.pickup as f32, f.arrival as f32);
            if k < 0.35 {
                motion::contact(
                    g,
                    Mat4::from_translation(ground),
                    pallet.size.x,
                    pallet.size.z,
                    0.47 * (1. - phase(k, 0., 0.35)),
                );
            }
            if pose.transfer < 0.96 {
                pallet.draw(g, cam, rigs, run, pose.load, tow);
            }
        }
    }
}

fn phase(t: f32, a: f32, b: f32) -> f32 {
    let f = ((t - a) / (b - a)).clamp(0., 1.);
    f * f * (3. - 2. * f)
}

struct Payload {
    source: Mat4,
    hold: Option<(Hold, Vec3)>,
    size: Vec3,
    hooks: Vec3,
}

impl Payload {
    fn prepare(run: &Run, cam: &Camera, rigs: &mut Rigs) -> Self {
        if let Some(cart) = run.cart {
            let f = Frame::new(cart.trailer.kind);
            let mesh = Vec3::from(rigs.book.envelopes[cart.trailer.kind.key()]);
            let size = Vec3::new(
                (f.half * 2.).max(mesh.x),
                f.deck() + mesh.y,
                ((f.half_width + f.radius * 0.3) * 2.).max(mesh.z),
            );
            return Self {
                source: trolley::suspension(cam, cart.trailer, f, f.axle).0,
                size,
                hold: None,
                hooks: Vec3::new(f.axle, f.deck() - 0.034, size.z * 0.5 + 0.058),
            };
        }
        let vehicle = field::chassis(
            run.source,
            (run.source.heading as f32 * 0.01).to_radians(),
            cam,
            0.,
            0.,
        );
        let hold = rigs
            .fit(&run.parts)
            .or_else(|| rigs.fit(STARTER))
            .expect("starter layout")
            .hold;
        let d = hold.style.size();
        let local = hold.front - Vec3::X * (d.length * 0.5);
        Self {
            source: vehicle * Mat4::from_translation(local),
            hold: Some((hold, local)),
            size: Vec3::new(d.length, 0.65f32.max(d.wall * 1.72), d.width),
            hooks: Vec3::new(d.length * 0.433, 0., d.width * 0.49 - d.gauge * 0.72),
        }
    }

    fn draw(&self, g: &mut Gpu, cam: &Camera, rigs: &Rigs, run: &Run, world: Mat4, tow: Tow) {
        if let Some(cart) = run.cart {
            trolley::parked(g, cam, tow, cart.trailer, None, cart.tires, Some(world));
        } else if let Some((hold, local)) = self.hold {
            let d = hold.style.size();
            block(
                g,
                world,
                -Vec3::Y * 0.024,
                Vec3::new(d.length * 0.962, 0.047, d.width - 2.27 * d.gauge),
                DARK,
            );
            for s in [-1., 1.] {
                block(
                    g,
                    world,
                    Vec3::new(0., -0.019, s * (d.width * 0.5 - d.gauge)),
                    Vec3::new(d.length * 0.958, 0.055, d.gauge),
                    paint(run.source.paint),
                );
            }
            Bed {
                anonymous: false,
                book: &rigs.book,
                cargo: &run.flight.items,
                raw: [run.flight.metal, run.flight.electronics],
                color: run.source.paint,
                hold,
                world: world * Mat4::from_translation(-local),
                grips: [None; 2],
                ppm: cam.scale * 1000.,
                open: 0.,
                detailed: tow.tier > 0 && cam.scale >= 0.024,
            }
            .contents(g);
        }
    }
}

// The aircraft lifts vertically before translating. Alternate tracks stay
// apart above the eaves. Attitude follows the load until the clamps release.
struct Course {
    home: Mat4,
    source: Mat4,
    dock: Vec3,
    height: f32,
    cruise: f32,
    sidestep: Vec3,
}
#[derive(Clone, Copy)]
struct Pose {
    vehicle: Mat4,
    load: Mat4,
    latch: f32,
    rotors: f32,
    transfer: f32,
}
impl Course {
    fn new(home: Mat4, load: &Payload, id: usize) -> Self {
        let side = if id % PER_LINE == 0 { -1. } else { 1. };
        let height = (load.size.y + 0.96).max(3.21);
        let dock = home.transform_point3(Vec3::new(1.47, 0.07, 0.));
        let cruise = (dock.y + 2.13).max(load.source.w_axis.y + 3.42)
            + if side < 0. { 0. } else { 1.98 }
            + 0.43 * (id / PER_LINE) as f32;
        Self {
            home,
            source: load.source,
            dock,
            height,
            cruise,
            sidestep: home.transform_vector3(Vec3::Z * side * 1.72),
        }
    }
    fn pose(&self, f: &Flight, tick: f32) -> Pose {
        let t = (tick - f.started as f32) / (f.pickup - f.started).max(1) as f32;
        let r = if f.carrying() {
            ((tick - f.pickup as f32) / (f.arrival - f.pickup).max(1) as f32).clamp(0., 1.)
        } else {
            0.
        };
        let rest = self.home.w_axis.truncate();
        let base = self.source.w_axis.truncate();
        let start = Quat::from_mat4(&self.source);
        let finish = Quat::from_mat4(&self.home);
        let mut pick = base + Vec3::Y * self.height;
        let high = self.cruise + self.height;
        let fly = phase(t, 0.136, 0.776);
        let empty = rest.lerp(pick, fly) + self.sidestep * (4. * fly * (1. - fly));
        let reach = phase(t, 0., 0.36);
        let descend = phase(t, 0.554, 0.925);
        pick = Vec3::new(
            empty.x,
            rest.y + (high - rest.y) * reach - (high - pick.y) * descend,
            empty.z,
        );
        let left = phase(r, 0., 0.283);
        let slide = phase(r, 0.168, 0.686);
        let place = phase(r, 0.595, 0.807);
        let transfer = phase(r, 0.794, 0.973);
        let return_home = phase(r, 0.812, 1.);
        let mut freight = base.lerp(self.dock, slide) + self.sidestep * (4. * slide * (1. - slide));
        freight.y = base.y + (self.cruise - base.y) * left - (self.cruise - self.dock.y) * place;
        let unloaded = finish.slerp(start, phase(t, 0.17, 0.798));
        let rotation = start.slerp(finish, slide);
        let mut plane = if r <= 0. {
            pick
        } else {
            freight + Vec3::Y * self.height
        };
        plane = plane.lerp(rest, return_home);
        let vehicle = Mat4::from_rotation_translation(if r <= 0. { unloaded } else { rotation }, plane);
        // Keep the frame level while the receiving lift lowers the load
        // inside the store. A trailer remains a single rigid assembly.
        freight.y -= transfer * (self.height + 0.26);
        Pose {
            vehicle,
            load: Mat4::from_rotation_translation(rotation, freight),
            latch: phase(t, 0.55, 0.992) * (1. - phase(r, 0.761, 0.841)),
            rotors: phase(t, 0., 0.14) * (1. - phase(r, 0.924, 1.)),
            transfer,
        }
    }
}

fn aircraft(g: &mut Gpu, world: Mat4, color: Vec3, lod: u8, tick: f32, id: usize, power: f32, reduced: bool) {
    // At 11 blades per rotor the rate is kept below the strobe threshold
    // of the field camera. Diagonally opposite fans spin together.
    let spin = if reduced {
        0.
    } else {
        (tick * 0.079 + id as f32 * 1.35).rem_euclid(std::f32::consts::TAU)
    };
    g.articulate(&Key::model("carrier", lod), world, color, Vec4::Y, |node| {
        let direction = match node.name.as_str() {
            "FanFL" | "FanRR" => 1.,
            "FanFR" | "FanRL" => -1.,
            _ => return node.local,
        };
        node.local * Mat4::from_rotation_y(direction * spin)
    });
    if power > 0. && lod > 0 && !reduced {
        motion::spot(
            g,
            world * Mat4::from_translation(Vec3::new(1.95, 0.61, 0.)),
            [0.269, 0.236],
            Vec3::new(1., 0.49, 0.128),
            0.38 * power,
        );
    }
}

const DARK: Vec3 = Vec3::new(0.04, 0.055, 0.068);
const STEEL: Vec3 = Vec3::new(0.39, 0.406, 0.429);
const AMBER: Vec3 = Vec3::new(0.79, 0.32, 0.052);
fn block(g: &mut Gpu, root: Mat4, at: Vec3, size: Vec3, tint: Vec3) {
    if size.min_element() > 0.0001 {
        g.draw(
            &Key::Cube,
            root * Mat4::from_translation(at) * Mat4::from_scale(size),
            tint,
            6.,
            1.,
        );
    }
}

fn spreader(g: &mut Gpu, p: Pose, hook: Vec3, fine: bool) {
    let spread = phase(p.latch, 0., 0.48);
    let reach = phase(p.latch, 0.28, 0.928);
    let grip = phase(p.latch, 0.904, 1.);
    let wide = (hook.z * 0.074).clamp(0.037, 0.108);
    for x in [-1., 1.] {
        for z in [-1., 1.] {
            let mount = p.vehicle.transform_point3(Vec3::new(x * 0.796, 0.103, z * 0.538));
            let outward =
                p.load
                    .transform_point3(Vec3::new(hook.x * x, hook.y, z * (hook.z + wide * (1. - grip))));
            let head = mount.lerp(Vec3::new(outward.x, mount.y - 0.218, outward.z), spread);
            let foot = head.lerp(outward, reach);
            shaft(g, mount, head, wide * 1.3, fine);
            shaft(g, head, head.lerp(foot, 0.536), wide, fine);
            shaft(g, head.lerp(foot, 0.42), foot, wide * 0.59, fine);
            if reach > 0.01 {
                pin(g, head, wide * 1.51 * spread, fine);
                let claw = Mat4::from_rotation_translation(Quat::from_mat4(&p.load), foot);
                block(
                    g,
                    claw,
                    Vec3::ZERO,
                    Vec3::new(2.94, 1.95, 1.53) * wide * reach,
                    AMBER,
                );
                let inset = (hook.z * 0.195).clamp(0.072, 0.29) * grip;
                block(
                    g,
                    claw,
                    Vec3::new(0., -wide * 0.61, -z * 0.5 * inset),
                    Vec3::new(wide * 2.7, wide * 0.82, inset),
                    STEEL,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use w22_protocol::{math::pt, state::Visitor};
    #[test]
    fn one_pose_per_carrier_is_continuous_across_pickup_and_touchdown() {
        for id in 0..10 {
            let pad = Mat4::from_rotation_translation(
                Quat::from_rotation_y(if id % 2 == 0 { 1.57 } else { -1.57 }),
                Vec3::new(0., 7., 6.),
            );
            let src = Mat4::from_rotation_translation(Quat::from_rotation_y(0.6), Vec3::new(26., 0.35, -4.));
            let payload = Payload {
                source: src,
                hold: None,
                size: Vec3::new(7., 2.46, 3.55),
                hooks: Vec3::ZERO,
            };
            let route = Course::new(pad, &payload, id);
            let mut f = Flight {
                carrier: id,
                owner: Visitor {
                    source: 3,
                    berth: 0,
                    ticket: 42,
                },
                kind: Freight::Raw,
                cart_id: 0,
                at: pt(26000, -4000),
                pad: pt(0, 6000),
                heading: 0,
                started: 3,
                pickup: 95,
                arrival: 232,
                items: vec![],
                metal: 0,
                electronics: 0,
            };
            assert!(route.pose(&f, 3.).vehicle.abs_diff_eq(pad, 0.0001));
            let before = route.pose(&f, 95.);
            assert_eq!(before.latch, 1.);
            assert!(before.load.abs_diff_eq(src, 0.0001));
            f.metal = 4;
            assert!(route.pose(&f, 95.).vehicle.abs_diff_eq(before.vehicle, 0.0001));
            assert!(route.pose(&f, 232.).vehicle.abs_diff_eq(pad, 0.0001));
            assert_eq!(route.pose(&f, 232.).latch, 0.);
            let mut prev = pad;
            for step in 3..=232 {
                let p = route.pose(&f, step as f32);
                assert!(p.vehicle.is_finite() && p.load.is_finite());
                assert!(p.vehicle.w_axis.distance(prev.w_axis) < 1.17);
                prev = p.vehicle;
            }
        }
    }
}
