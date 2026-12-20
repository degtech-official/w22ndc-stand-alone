//! A transfer can prepare while Unload is running. It may lift a
//! pallet only after a delivery event for this vehicle appears in the
//! owner's projection. Rejoining a room never replays an old delivery.
use super::{
    Key,
    camera::Camera,
    field,
    freight::Freight,
    gpu::Gpu,
    layout::Hold,
    mesh::bogie::Frame,
    motion::Rigs,
    paint,
    salvage::has_load,
    trolley::{self, pin, shaft},
};
use glam::{Mat4, Quat, Vec3};
use std::collections::BTreeMap;
use w22_protocol::{
    catalog::{Item, Part},
    math::Id,
    state::{Body, TaskKind, View, Wait},
};

struct Delivery {
    start: i64,
    due: i64,
    accepted: Option<i64>,
    body: Body,
    load: Vec<Item>,
    raw: [i64; 2],
    parts: Vec<Part>,
    tires: trolley::Pose,
}
impl Delivery {
    fn has_tray(&self) -> bool {
        self.raw != [0, 0] || self.load.iter().any(|e| !e.tow)
    }
}
#[derive(Default)]
pub(super) struct Depot(BTreeMap<Id, Delivery>);

impl Depot {
    pub fn reset(&mut self) {
        self.0.clear();
    }
    pub fn sync<'a>(
        &mut self,
        v: &'a View,
        previous: i64,
        wheels: &trolley::Trolleys,
        unit: &impl Fn(Id) -> Option<&'a w22_protocol::state::Unit>,
    ) {
        if v.center.hp <= 0 {
            self.reset();
            return;
        }
        self.0.retain(|id, d| {
            let Some(u) = unit(*id).filter(|u| u.linked && u.body.hp > 0 && u.body.side == v.side) else {
                return false;
            };
            if let Some(done) = d.accepted {
                return v.tick - done <= 102;
            }
            let raw = d.load.is_empty();
            if let Some(event) = v.log.iter().rev().take_while(|e| e.tick > previous).find(|e| {
                e.object == *id
                    && e.tick <= v.tick
                    && if raw {
                        e.code == "UNLOADED"
                    } else {
                        e.code == "DELIVERED" && e.value > 0
                    }
            }) && u.body.trailer.is_none()
                && !has_load(u)
            {
                d.accepted = Some(event.tick);
                d.due = event.tick;
                return true;
            }
            if let Some(task) = unloading(v, u) {
                d.body = u.body;
                d.due = v.tick + task.left;
                d.tires = wheels.snapshot(*id);
                true
            } else {
                false
            }
        });
        for u in &v.units {
            let Some(task) = unloading(v, u) else { continue };
            let id = u.body.id;
            self.0.entry(id).or_insert_with(|| Delivery {
                body: u.body,
                start: previous,
                due: v.tick + task.left,
                accepted: None,
                load: u.cargo.clone(),
                raw: [u.systems.metal, u.systems.electronics],
                parts: u.parts.iter().map(|p| p.kind).collect(),
                tires: wheels.snapshot(id),
            });
        }
    }
    pub fn draw(&self, g: &mut Gpu, cam: &Camera, v: &View, tick: f32, lod: u8, rigs: &mut Rigs) {
        if cam.scale < 0.008 {
            return;
        }
        for d in self.0.values() {
            if !cam.contains(d.body.at, 23600) {
                continue;
            }
            let Some(rig) = rigs.fit(&d.parts) else {
                continue;
            };
            let clock = Clock::at(d, tick);
            let yaw = (d.body.heading as f32 * 0.01).to_radians();
            let world = field::chassis(d.body, yaw, cam, 0., 0.);
            let detailed = lod > 0 && cam.scale >= 0.028;
            if d.has_tray() {
                let Some(lane) = v.shop.lanes.iter().min_by_key(|lane| lane.at.range2(d.body.at)) else {
                    continue;
                };
                let mut receiving = cam.world(v.shop.hall.at, 100.);
                receiving.x = lane.at.x as f32 * 0.001;
                let station = Machine::locate(receiving, v.shop.sy as f32, world, rig.hold);
                station.load(g, clock, d, rig.hold, rigs, cam.scale * 1000., detailed);
            }
            if let Some(hitch) = d.body.trailer {
                let trailer = trolley::Tow {
                    body: d.body,
                    world,
                    anchor: rig.rear_socket,
                    tier: lod,
                    tick,
                    reduced: false,
                };
                let height = rigs.book.envelopes[hitch.kind.key()][1];
                let lift = Elevator {
                    cam,
                    trailer,
                    hitch,
                    level: height,
                    pose: d.tires,
                };
                lift.receive(g, clock);
            }
        }
    }
}

fn unloading<'a>(v: &View, u: &'a w22_protocol::state::Unit) -> Option<&'a w22_protocol::state::Task> {
    if u.body.side != v.side || !u.linked || u.body.hp <= 0 || (!has_load(u) && u.body.trailer.is_none()) {
        return None;
    }
    u.queue.iter().find(|t| {
        if t.target != v.shop.storage.id || !t.running || t.wait != Wait::None {
            return false;
        }
        // A partial inventory transfer leaves the pallet on the vehicle.
        match t.kind {
            TaskKind::Unload => u.systems.metal == 0 && u.systems.electronics == 0 && !u.cargo.is_empty(),
            TaskKind::UnloadRaw => {
                u.cargo.is_empty()
                    && t.work.metal == u.systems.metal
                    && t.work.electronics == u.systems.electronics
            }
            _ => false,
        }
    })
}
fn phase(t: f32, a: f32, b: f32) -> f32 {
    let f = ((t - a) / (b - a)).clamp(0., 1.);
    f * f * (3. - 2. * f)
}
#[derive(Clone, Copy)]
struct Clock {
    ready: f32,
    after: f32,
    taken: bool,
}
impl Clock {
    fn at(d: &Delivery, tick: f32) -> Self {
        let after = d.accepted.map_or(0., |t| (tick - t as f32).max(0.));
        let ready = ((tick - d.start as f32) / (d.due - d.start).max(1) as f32).clamp(0., 1.);
        Self {
            ready,
            after,
            taken: d.accepted.is_some(),
        }
    }
}
const DARK: Vec3 = Vec3::new(0.04, 0.055, 0.068);
const STEEL: Vec3 = Vec3::new(0.39, 0.406, 0.429);
const AMBER: Vec3 = Vec3::new(0.79, 0.32, 0.052);
fn block(g: &mut Gpu, m: Mat4, at: Vec3, size: Vec3, tint: Vec3) {
    if size.min_element() <= 0.0001 {
        return;
    }
    g.draw(
        &Key::Cube,
        m * Mat4::from_translation(at) * Mat4::from_scale(size),
        tint,
        6.,
        1.,
    );
}

fn arm(g: &mut Gpu, start: Vec3, end: Vec3, color: Vec3, fine: bool) {
    let axis = end - start;
    let length = axis.length();
    if length < 0.042 {
        return;
    }
    let head = Mat4::from_translation(start) * Mat4::from_rotation_y(-axis.z.atan2(axis.x));
    let stride = length / 5.;
    let gauge = (length * 0.68).min(1.);
    for i in 0..5 {
        let current = (1.68 - i as f32 * 0.226) * gauge;
        let m = head
            * Mat4::from_translation(Vec3::X * (i as f32 * stride))
            * Mat4::from_scale(Vec3::new(stride, current, current));
        g.draw(&Key::Boom(fine), m, color, 0., 1.);
    }
    for z in [-1., 1.] {
        let p = head.transform_point3(Vec3::new(0., -1.42, 0.159 * z));
        let q = head.transform_point3(Vec3::new((length * 0.28).min(3.77), -0.18, 0.20 * z));
        shaft(g, p, q, 0.083 * gauge, fine);
    }
}
struct Machine {
    /// Pose of the centre of the removable pallet and its roof receiver.
    source: Mat4,
    dock: Mat4,
    base: Vec3,
    local: Vec3,
}
impl Machine {
    fn locate(hall: Vec3, back: f32, vehicle: Mat4, hold: Hold) -> Self {
        let local = hold.front - Vec3::X * (hold.style.size().length * 0.5);
        let source = vehicle * Mat4::from_translation(local);
        // The belt runs under the common roof at local X = -4.803.
        // Transfer directly over the nearest line, mirrored with the shed.
        let dock = Mat4::from_translation(hall + Vec3::new(0., 6.768, -back * super::workshop::CONVEYOR_X));
        let base = hall + Vec3::new(0., 6.38, back * 6.779);
        Self {
            source,
            dock,
            base,
            local,
        }
    }
    fn place(&self, after: f32) -> Mat4 {
        let from = self.source.w_axis.truncate();
        let to = self.dock.w_axis.truncate();
        let high = (to.y + 0.93).max(from.y + 1.51);
        let travel = phase(after, 20., 52.);
        let mut top = from.lerp(to, travel);
        top.y =
            from.y + (high - from.y) * phase(after, 0., 21.) - (high - to.y + 1.11) * phase(after, 52., 78.);
        let a = Quat::from_mat4(&self.source);
        let b = Quat::from_mat4(&self.dock);
        Mat4::from_rotation_translation(a.slerp(b, travel), top)
    }
    fn load(
        &self,
        g: &mut Gpu,
        c: Clock,
        delivery: &Delivery,
        hold: Hold,
        rigs: &Rigs,
        ppm: f32,
        fine: bool,
    ) {
        if c.after >= 96. {
            return;
        }
        let d = hold.style.size();
        let color = paint(delivery.body.paint);
        let height = 0.914f32.max(d.wall * 1.95);
        let pallet = self.place(c.after);
        let p = pallet.w_axis.truncate();
        let arrive = phase(c.ready, 0.09, 0.62);
        let back = phase(c.after, 77., 91.);
        let up = phase(c.ready, 0., 0.22) * (1. - phase(c.after, 84., 96.));
        let base = self.base;
        let rail_height = (self.dock.w_axis.y + 2.52).max(self.source.w_axis.y + 3.06);
        let turret = base + Vec3::Y * ((rail_height - base.y) * up);
        let far = Vec3::new(p.x, turret.y, p.z);
        let head = turret.lerp(far, arrive * (1. - back));
        let drop = phase(c.ready, 0.52, 0.94) * (1. - phase(c.after, 66., 80.));
        let shoe = head.lerp(p + Vec3::Y * height, drop);
        if up > 0. {
            shaft(g, base, turret, 0.331, fine);
            pin(g, base, 0.62 * up, fine);
            pin(g, turret, 0.389 * up, fine);
            arm(g, turret, head, color, fine);
            pin(g, head, 0.214 * up, fine);
            shaft(g, head, shoe, 0.057, fine);
            pin(g, shoe, 0.097 * up, fine);
        }
        let dock_open = phase(c.after, 24., 47.) * (1. - phase(c.after, 76., 93.));
        if dock_open > 0. {
            let width = (d.width + 0.192).min(2.093);
            let length = d.length + 0.207;
            block(
                g,
                self.dock,
                Vec3::new(0., -0.032, 0.),
                Vec3::new(length, 0.088, width),
                DARK,
            );
            for s in [-1., 1.] {
                let flap = (1. - dock_open) * width * 0.5;
                block(
                    g,
                    self.dock,
                    Vec3::new(0., 0.024, s * (width - flap) * 0.5),
                    Vec3::new(length, 0.048, flap),
                    STEEL,
                );
                block(
                    g,
                    self.dock,
                    Vec3::new(0., 0.04, s * width * 0.5),
                    Vec3::new(length, 0.085, 0.037),
                    AMBER,
                );
            }
        }
        let spread = phase(c.ready, 0.25, 0.62) * (1. - phase(c.after, 69., 86.));
        if spread > 0. {
            let engaged = phase(c.ready, 0.70, 0.97) * (1. - phase(c.after, 65., 78.));
            for x in [-1., 1.] {
                for z in [-1., 1.] {
                    let pick = Vec3::new(x * d.length * 0.455, 0., z * (d.width * 0.49 - d.gauge * 0.72));
                    let edge = pallet.transform_point3(pick);
                    let top = shoe + (edge - p) * (spread * 0.96);
                    shaft(g, shoe, top, d.gauge * 1.35, fine);
                    shaft(g, top, top.lerp(edge, engaged), d.gauge * 0.718, fine);
                }
            }
        }
        if c.taken && c.after < 77. {
            block(
                g,
                pallet,
                -Vec3::Y * 0.024,
                Vec3::new(d.length * 0.962, 0.047, d.width - 2.27 * d.gauge),
                DARK,
            );
            for s in [-1., 1.] {
                block(
                    g,
                    pallet,
                    Vec3::new(0., -0.019, s * (d.width * 0.5 - d.gauge)),
                    Vec3::new(d.length * 0.958, 0.055, d.gauge),
                    color,
                );
            }
            Freight {
                book: &rigs.book,
                cargo: &delivery.load,
                raw: delivery.raw,
                color: delivery.body.paint,
                hold,
                world: pallet * Mat4::from_translation(-self.local),
                grips: [None; 2],
                ppm,
                open: 0.,
                detailed: fine,
            }
            .contents(g);
        }
    }
}

// Oversized cargo cannot fit through the hand-off slot on the roof.
// Its two wheel sets lower together on the receiving platform.
struct Elevator<'a> {
    cam: &'a Camera,
    trailer: trolley::Tow,
    hitch: w22_protocol::state::Trailer,
    level: f32,
    pose: trolley::Pose,
}
impl Elevator<'_> {
    fn receive(self, g: &mut Gpu, c: Clock) {
        if c.after >= 74. {
            return;
        }
        let f = Frame::new(self.hitch.kind);
        let (ground, _) = trolley::suspension(self.cam, self.hitch, f, f.axle);
        let unfold = phase(c.ready, 0.07, 0.66) * (1. - phase(c.after, 58., 74.));
        let width = (f.half_width + 0.101) * 2.;
        let length = (f.half + 0.105) * 2.;
        let depth = (f.deck() + self.level + 0.28) * phase(c.after, 13., 51.);
        if unfold > 0. {
            let surface = ground * Mat4::from_translation(Vec3::Y * (0.091 * unfold - 0.087));
            block(
                g,
                surface,
                Vec3::new(0., -0.044, 0.),
                Vec3::new(length, 0.09, width),
                DARK,
            );
            for s in [-1., 1.] {
                let edge = s * width * 0.49;
                block(
                    g,
                    surface,
                    Vec3::new(0., 0.018, edge),
                    Vec3::new(length, 0.069, 0.121),
                    STEEL,
                );
                for i in -3..=3 {
                    block(
                        g,
                        surface,
                        Vec3::new(i as f32 * length * 0.143, 0.054, edge),
                        Vec3::new(length * 0.051, 0.02, 0.125),
                        AMBER,
                    );
                }
                let close = phase(c.after, 49., 63.);
                let flap = width * 0.5 * close;
                block(
                    g,
                    surface,
                    Vec3::new(0., 0.013, s * (width - flap) * 0.5),
                    Vec3::new(length, 0.038, flap),
                    STEEL * 0.575,
                );
            }
        }
        if c.taken && c.after < 52. {
            trolley::receive(
                g,
                self.cam,
                self.trailer,
                self.pose,
                phase(c.after, 0., 13.),
                depth,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{mesh::cradle::Style, workshop::CONVEYOR_X};
    #[test]
    fn pallet_rises_before_crossing_to_the_conveyor_in_all_corners() {
        for sx in [-1., 1.] {
            for sy in [-1., 1.] {
                for i in 0..5 {
                    let receiving = Vec3::new(sx * (192. + i as f32 * 6.4), 1.1, sy * 175.);
                    for style in [
                        Style::Wings,
                        Style::Drawer,
                        Style::Rollers,
                        Style::Twin,
                        Style::RearM,
                        Style::RearL,
                    ] {
                        let hold = Hold {
                            style,
                            front: Vec3::new(0.3, 1.18, 0.),
                            support: None,
                        };
                        let unit = Mat4::from_translation(receiving + Vec3::new(7. * sx, 0., -13. * sy))
                            * Mat4::from_rotation_y(1.87 * sx * sy);
                        let machine = Machine::locate(receiving, sy, unit, hold);
                        let placed = machine.place(0.) * Mat4::from_translation(-machine.local);
                        assert!(placed.abs_diff_eq(unit, 0.00005));
                        let target = receiving + Vec3::new(0., 6.768, -sy * CONVEYOR_X);
                        for step in 0..=156 {
                            let t = step as f32 * 0.5;
                            let m = machine.place(t);
                            assert!((m.determinant() - 1.).abs() < 1e-5);
                            let p = m.w_axis.truncate();
                            if t <= 20. {
                                assert!(
                                    ((p - machine.source.w_axis.truncate()) * Vec3::new(1., 0., 1.)).length()
                                        < 0.00006
                                );
                            } else if t < 52. {
                                assert!(p.y > target.y + 0.87);
                            } else {
                                assert!(((p - target) * Vec3::new(1., 0., 1.)).length() < 0.00006);
                            }
                        }
                    }
                }
            }
        }
    }
}
