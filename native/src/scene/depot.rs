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
    trolley::{self, pin, shaft},
};
use glam::{Mat4, Quat, Vec3};
use w22_protocol::{
    catalog::{Item, Part},
    math::{BATCH, Id},
    state::{Body, HOIST_RETURN, Task, TaskKind, Trailer, Unit, View, Wait},
};

#[derive(Clone, Copy)]
struct Tail {
    serial: Id,
    trailer: Trailer,
    previous: Option<Trailer>,
    tires: trolley::Pose,
}
struct Delivery {
    start: i64,
    due: i64,
    accepted: Option<i64>,
    body: Body,
    load: Vec<Item>,
    raw: [i64; 2],
    parts: Vec<Part>,
    tail: Option<Tail>,
}
impl Delivery {
    fn plan(u: &Unit, task: &Task, tick: i64, wheels: &trolley::Trolleys) -> Option<Self> {
        let raw = task.kind == TaskKind::UnloadRaw;
        let load: Vec<Item> = if raw {
            vec![]
        } else {
            u.cargo.iter().filter(|item| !item.tow).copied().collect()
        };
        let tail = if !raw && load.is_empty() {
            let index = u.wagons.len();
            Some(Tail {
                serial: u.cargo.iter().rev().find(|k| k.tow)?.id,
                trailer: u.train().last()?,
                previous: index.checked_sub(1).and_then(|i| u.train().nth(i)),
                tires: wheels.snapshot(u.body.id, index),
            })
        } else {
            None
        };
        Some(Self {
            body: u.body,
            start: task.started - 1,
            due: tick + task.left,
            accepted: None,
            load,
            raw: if raw {
                [u.systems.metal, u.systems.electronics]
            } else {
                [0, 0]
            },
            parts: u.parts.iter().map(|p| p.kind).collect(),
            tail,
        })
    }
    fn transferred(&self, u: &Unit) -> bool {
        if let Some(tail) = self.tail {
            u.cargo.iter().all(|k| k.id != tail.serial)
        } else if self.raw != [0, 0] {
            u.systems.metal == 0 && u.systems.electronics == 0
        } else {
            !u.cargo.iter().any(|k| !k.tow)
        }
    }
}

#[derive(Default)]
pub(super) struct Depot(Vec<Delivery>);
impl Depot {
    pub fn reset(&mut self) {
        self.0.clear();
    }
    pub fn sync<'a>(
        &mut self,
        v: &'a View,
        previous: i64,
        wheels: &trolley::Trolleys,
        unit: &impl Fn(Id) -> Option<&'a Unit>,
    ) {
        if v.center.hp <= 0 {
            self.reset();
            return;
        }
        // Keep a committed stroke even when the carrier has left or lost
        // radio. Nothing about its new position is needed to finish the lift.
        self.0.retain_mut(|d| {
            if let Some(done) = d.accepted {
                return v.tick - done <= HOIST_RETURN + 3 * BATCH;
            }
            let Some(u) = unit(d.body.id).filter(|u| u.linked && u.body.hp > 0 && u.body.side == v.side)
            else {
                return false;
            };
            if let Some(event) = v.log.iter().rev().take_while(|e| e.tick > previous).find(|e| {
                e.object == d.body.id
                    && e.tick <= v.tick
                    && if d.raw != [0, 0] {
                        e.code == "UNLOADED"
                    } else {
                        e.code == "DELIVERED" && e.value > 0
                    }
            }) && d.transferred(u)
            {
                d.accepted = Some(event.tick);
                d.due = event.tick;
                return true;
            }
            let Some(t) = unloading(v, u).filter(|t| t.started - 1 == d.start) else {
                return false;
            };
            d.body = u.body;
            d.due = v.tick + t.left;
            true
        });
        if self.0.iter().all(|d| d.accepted.is_some())
            && let Some(next) = v
                .units
                .iter()
                .find_map(|u| Delivery::plan(u, unloading(v, u)?, v.tick, wheels))
        {
            self.0.push(next);
        }
    }
    pub fn draw(&self, g: &mut Gpu, cam: &Camera, v: &View, tick: f32, lod: u8, rigs: &mut Rigs) {
        if cam.scale < 0.008 {
            return;
        }
        for d in &self.0 {
            let clock = Clock::at(d, tick);
            if clock.after >= 96. || tick < d.start as f32 {
                continue;
            }
            let origin = d.tail.map_or(d.body.at, |t| t.trailer.at);
            let Some(lane) = v.shop.lanes.iter().min_by_key(|lane| lane.at.range2(origin)) else {
                continue;
            };
            let mid = origin.offset((lane.at.x - origin.x) / 2, (v.shop.hall.at.y - origin.y) / 2);
            let radius = 15000 + (lane.at.x - origin.x).abs() / 2 + (v.shop.hall.at.y - origin.y).abs() / 2;
            if !cam.contains(mid, radius) {
                continue;
            }
            let Some(rig) = rigs.fit(&d.parts) else {
                continue;
            };
            let yaw = (d.body.heading as f32 * 0.01).to_radians();
            let world = field::chassis(d.body, yaw, cam, 0., 0.);
            let mut receiving = cam.world(v.shop.hall.at, 100.);
            receiving.x = lane.at.x as f32 * 0.001;
            let mut station = Machine::locate(receiving, v.shop.sy as f32, world, rig.hold);
            let tow = trolley::Tow {
                body: d.body,
                world,
                anchor: rig.rear_socket,
                tier: lod,
                tick,
                reduced: false,
            };
            if let Some(tail) = d.tail {
                let frame = Frame::new(tail.trailer.kind);
                station.source = trolley::suspension(cam, tail.trailer, frame, frame.axle).0;
                station.local = Vec3::ZERO;
            }
            station.load(g, clock, d, rig.hold, rigs, cam, tow);
        }
    }
}
fn unloading<'a>(v: &View, u: &'a Unit) -> Option<&'a Task> {
    if u.body.side != v.side || !u.linked || u.body.hp <= 0 {
        return None;
    }
    u.queue.iter().find(|t| {
        if t.target != v.shop.storage.id || !t.running || t.wait != Wait::None || t.left <= 0 || t.started < 0
        {
            return false;
        }
        match t.kind {
            TaskKind::Unload => !u.cargo.is_empty(),
            TaskKind::UnloadRaw => u.systems.metal > 0 || u.systems.electronics > 0,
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
        let after = d.accepted.map_or(0., |t| (tick - t as f32).max(0.)) * (96. / HOIST_RETURN as f32);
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
        // The belt runs under the common roof.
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
        let high = (to.y + 1.21).max(from.y + 1.51);
        let travel = phase(after, 20., 52.);
        let mut top = from.lerp(to, travel);
        top.y =
            from.y + (high - from.y) * phase(after, 4., 20.) - (high - to.y - 0.123) * phase(after, 52., 64.);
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
        cam: &Camera,
        tow: trolley::Tow,
    ) {
        if c.after >= 96. {
            return;
        }
        let d = hold.style.size();
        let fine = tow.tier > 0 && cam.scale >= 0.028;
        let ppm = cam.scale * 1000.;
        let (size, gauge, hook) = if let Some(tail) = delivery.tail {
            let f = Frame::new(tail.trailer.kind);
            let e = Vec3::from(rigs.book.envelopes[tail.trailer.kind.key()]);
            let dimensions = Vec3::new(
                (f.half * 2.).max(e.x),
                f.deck() + e.y,
                ((f.half_width + f.radius * 0.3) * 2.).max(e.z),
            );
            (
                dimensions,
                0.045,
                Vec3::new(f.axle, f.deck() - 0.034, dimensions.z * 0.50),
            )
        } else {
            (
                Vec3::new(d.length, 0.65f32.max(d.wall * 1.72), d.width),
                d.gauge,
                Vec3::new(d.length * 0.455, 0., d.width * 0.49 - d.gauge * 0.72),
            )
        };
        let color = paint(delivery.body.paint);
        let height = size.y + 0.53;
        let pallet = self.place(c.after);
        let p = pallet.w_axis.truncate();
        let arrive = phase(c.ready, 0.09, 0.62);
        let back = phase(c.after, 77., 91.);
        let up = phase(c.ready, 0., 0.22) * (1. - phase(c.after, 84., 96.));
        let base = self.base;
        let rail_height = (self.dock.w_axis.y + 1.21).max(self.source.w_axis.y + 1.51) + height + 0.93;
        let turret = base + Vec3::Y * ((rail_height - base.y) * up);
        let far = Vec3::new(p.x, turret.y, p.z);
        let head = turret.lerp(far, arrive * (1. - back));
        let drop = phase(c.ready, 0.52, 0.94) * (1. - phase(c.after, 66., 76.));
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
        receiver(g, self.dock, c.after, size, fine);
        let spread = phase(c.ready, 0.25, 0.62) * (1. - phase(c.after, 67., 77.));
        if spread > 0. {
            let engaged = phase(c.ready, 0.70, 0.97) * (1. - phase(c.after, 64., 69.));
            for x in [-1., 1.] {
                for z in [-1., 1.] {
                    let pick = hook * Vec3::new(x, 1., z);
                    let edge = pallet.transform_point3(pick);
                    let top = shoe + (edge - p - Vec3::Y * pick.y) * spread;
                    let grip = top.lerp(edge, engaged);
                    shaft(g, shoe, top, gauge * 1.35, fine);
                    shaft(g, top, grip, gauge * 0.718, fine);
                    if engaged > 0. && delivery.tail.is_some() {
                        let socket = pallet.transform_vector3(Vec3::new(0., 0., -z * gauge * 3.94));
                        shaft(g, grip, grip + socket * engaged, gauge * 0.94, fine);
                        pin(g, grip, gauge * 1.35 * engaged, fine);
                    }
                }
            }
        }
        if c.taken && c.after < 80. {
            if let Some(t) = delivery.tail {
                let release = phase(c.after, 0., 4.);
                trolley::receive(
                    g,
                    cam,
                    tow.behind(cam, t.previous),
                    t.trailer,
                    t.tires,
                    release,
                    pallet,
                );
                return;
            }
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

/// The receiver closes around the actual payload. Its skirts and
/// shutters cover all six faces before the warehouse takes over.
fn receiver(g: &mut Gpu, dock: Mat4, after: f32, size: Vec3, fine: bool) {
    let extend = phase(after, 20., 46.);
    if extend <= 0. {
        return;
    }
    let length = size.x + 0.38;
    let width = size.z + 0.295;
    let slide = phase(after, 80., 95.);
    let height = (size.y + 0.38) * phase(after, 54., 70.) * (1. - slide);
    let sealed = phase(after, 70., 79.);
    let span = length * extend;
    let depth = width * extend;
    let root = dock * Mat4::from_translation(-Vec3::Y * (0.175 * slide));
    block(g, root, Vec3::ZERO, Vec3::new(span, 0.12, depth), DARK);
    for s in [-1., 1.] {
        let zm = s * (depth * 0.5 - 0.037);
        let xm = s * (span * 0.5 - 0.035);
        block(
            g,
            root,
            Vec3::new(0., height * 0.5, zm),
            Vec3::new(span, height, 0.073),
            DARK,
        );
        block(
            g,
            root,
            Vec3::new(xm, height * 0.5, 0.),
            Vec3::new(0.073, height, depth),
            DARK,
        );
        block(
            g,
            root,
            Vec3::new(0., height + 0.03, zm),
            Vec3::new(span, 0.088, 0.087),
            AMBER,
        );
        block(
            g,
            root,
            Vec3::new(xm, height + 0.045, 0.),
            Vec3::new(0.083, 0.065, depth),
            STEEL,
        );
        if fine && height > 0. {
            for i in -1..=1 {
                block(
                    g,
                    root,
                    Vec3::new(span * 0.375 * i as f32, height * 0.5, zm),
                    Vec3::new(0.083, height, 0.104),
                    STEEL,
                );
                block(
                    g,
                    root,
                    Vec3::new(xm, height * 0.5, depth * 0.36 * i as f32),
                    Vec3::new(0.104, height, 0.093),
                    STEEL,
                );
            }
        }
        let reach = depth * sealed * 0.501;
        block(
            g,
            root,
            Vec3::new(0., height, s * (depth - reach) * 0.5),
            Vec3::new(span, 0.104, reach),
            STEEL,
        );
        if reach > 0. {
            block(
                g,
                root,
                Vec3::new(0., height + 0.057, s * (depth * 0.5 - reach * 0.94)),
                Vec3::new(span, 0.023, 0.06),
                AMBER,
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
