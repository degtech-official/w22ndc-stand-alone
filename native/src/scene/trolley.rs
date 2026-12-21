//! Client presentation of an already observed tow. No simulation input
//! comes from these transforms. All wheel distances use successive public
//! poses of the trailer, including the lateral arc of a caster in a turn.
use super::{Key, camera::Camera, gpu::Gpu, mesh::bogie::Frame, motion, paint};
use glam::{Mat4, Quat, Vec2, Vec3};
use std::{
    collections::BTreeMap,
    f32::consts::{FRAC_PI_2, PI, TAU},
};
use w22_protocol::{
    math::{Id, delta, offset_at},
    state::{Body, Trailer},
};

const RAD: f32 = PI / 18000.;
const ATTACH: f32 = 44.;
const CORNERS: [(f32, f32); 4] = [(1., -1.), (1., 1.), (-1., -1.), (-1., 1.)];

#[derive(Default, Clone, Copy)]
struct Wheel {
    steer: f32,
    roll: f32,
}
impl Wheel {
    fn moved(self, path: Vec2, radius: f32) -> Self {
        if path.length_squared() < 0.00000225 {
            return self;
        }
        // The same wheel line has two directions. When backing up keep
        // the nearer orientation and change the sign of the tyre travel.
        let turn = (path.y.atan2(path.x) - self.steer + FRAC_PI_2).rem_euclid(PI) - FRAC_PI_2;
        let steer = self.steer + turn;
        let roll = self.roll + Vec2::from_angle(steer).dot(path) / radius;
        Self { steer, roll }
    }
}
#[derive(Clone, Copy)]
pub(super) struct Pose {
    stage: f32,
    tires: [Wheel; 4],
}
impl Pose {
    fn new(stage: f32) -> Self {
        Self {
            stage,
            tires: [Wheel::default(); 4],
        }
    }
    fn unit(&self) -> Self {
        Self {
            stage: self.stage,
            tires: self.tires.map(|wheel| Wheel {
                steer: wheel.steer.rem_euclid(TAU),
                roll: wheel.roll.rem_euclid(TAU),
            }),
        }
    }
    fn interpolate(self, end: Self, k: f32) -> Self {
        let lerp = |a: f32, b: f32| a + (b - a) * k;
        Self {
            stage: lerp(self.stage, end.stage),
            tires: std::array::from_fn(|i| Wheel {
                steer: lerp(self.tires[i].steer, end.tires[i].steer),
                roll: lerp(self.tires[i].roll, end.tires[i].roll),
            }),
        }
    }
}

// A fresh observation can arrive before the display reaches the previous
// one. Keep the unwrapped wheel angles for exactly that unfinished turn.
struct Prior {
    before: Trailer,
    then: i64,
    from: Pose,
    to: Pose,
}

struct Motion {
    prior: Option<Prior>,
    before: Trailer,
    last: Trailer,
    then: i64,
    now: i64,
    from: Pose,
    to: Pose,
}

impl Motion {
    fn new(t: Trailer, now: i64, observed: Option<i64>) -> Self {
        let start = observed.unwrap_or(now);
        let stage = if observed.is_some() { 0. } else { ATTACH };
        let from = Pose::new(stage);
        let to = Pose::new((stage + (now - start) as f32).min(ATTACH));
        Self {
            prior: None,
            before: t,
            last: t,
            then: start,
            now,
            from,
            to,
        }
    }
    fn advance(&mut self, t: Trailer, tick: i64) {
        let old = self.last;
        let f = Frame::new(t.kind);
        let dt = (tick - self.now) as f32;
        let yaw = delta(old.heading, t.heading) as f32 * RAD;
        let mid = old.heading as f32 * RAD + yaw * 0.5;
        let distance = Vec2::new((t.at.x - old.at.x) as f32, (t.at.y - old.at.y) as f32) * 0.001;
        let chord = Vec2::from_angle(-mid).rotate(distance);
        let swing = 2. * (yaw * 0.5).sin();
        self.prior = Some(Prior {
            before: self.before,
            then: self.then,
            from: self.from,
            to: self.to,
        });
        self.from = self.to.unit();
        let driving = t.at != old.at || t.heading != old.heading;
        self.to = Pose {
            stage: if driving {
                ATTACH
            } else {
                (self.from.stage + dt).min(ATTACH)
            },
            tires: std::array::from_fn(|i| {
                let (front, side) = CORNERS[i];
                let path = chord + Vec2::new(-side * f.track, front * f.axle) * swing;
                self.from.tires[i].moved(path, f.radius)
            }),
        };
        self.before = old;
        self.last = t;
        self.then = self.now;
        self.now = tick;
    }
    fn segment(&self, tick: f32) -> (Trailer, Trailer, Pose, Pose, f32) {
        let phase = |a: i64, b: i64| {
            if b <= a {
                1.
            } else {
                ((tick - a as f32) / (b - a) as f32).clamp(0., 1.)
            }
        };
        if tick < self.then as f32
            && let Some(p) = &self.prior
        {
            (p.before, self.before, p.from, p.to, phase(p.then, self.then))
        } else {
            (
                self.before,
                self.last,
                self.from,
                self.to,
                phase(self.then, self.now),
            )
        }
    }
    fn sample(&self, tick: f32) -> Pose {
        let (_, _, from, to, phase) = self.segment(tick);
        from.interpolate(to, phase)
    }
    fn trailer(&self, tick: f32) -> Trailer {
        let (before, last, _, _, phase) = self.segment(tick);
        super::frame::trailer(Some(before), last, phase)
    }
}

#[derive(Default)]
pub(super) struct Trolleys(BTreeMap<(Id, usize), Motion>);

impl Trolleys {
    pub fn reset(&mut self) {
        self.0.clear();
    }
    pub fn observe(&mut self, b: Body, wagons: &[Trailer], now: i64, began: Option<i64>) {
        if b.hp <= 0 || b.trailer.is_none() {
            return;
        }
        // Indices stay stable through an ordinary pickup and a tail-first delivery.
        for (index, t) in b.trailer.into_iter().chain(wagons.iter().copied()).enumerate() {
            let key = (b.id, index);
            if let Some(m) = self.0.get_mut(&key).filter(|m| m.last.kind == t.kind) {
                m.advance(t, now);
            } else {
                self.0.insert(key, Motion::new(t, now, began));
            }
        }
    }
    pub fn snapshot(&self, id: Id, index: usize) -> Pose {
        self.0
            .get(&(id, index))
            .map_or_else(|| Pose::new(ATTACH), |m| m.to)
    }
    pub fn finish(&mut self, now: i64) {
        self.0.retain(|_, m| m.now == now);
    }
    fn train(&self, id: Id) -> impl Iterator<Item = &Motion> {
        self.0.range((id, 0)..=(id, usize::MAX)).map(|(_, m)| m)
    }
    pub fn in_view(&self, id: Id, cam: &Camera) -> bool {
        self.train(id).any(|m| cam.contains(m.last.at, 6800))
    }
    pub fn draw(&self, g: &mut Gpu, cam: &Camera, t: Tow) {
        let mut previous = None;
        for m in self.train(t.body.id) {
            let trailer = m.trailer(t.tick);
            if cam.contains(trailer.at, 7200) {
                let pose = if t.reduced {
                    Pose::new(ATTACH)
                } else {
                    m.sample(t.tick)
                };
                draw(g, cam, t.behind(cam, previous), trailer, pose, 0., None)
            }
            previous = Some(trailer);
        }
    }
}
#[derive(Clone, Copy)]
pub(super) struct Tow {
    pub body: Body,
    pub world: Mat4,
    pub anchor: Vec3,
    pub tier: u8,
    pub tick: f32,
    pub reduced: bool,
}

impl Tow {
    pub fn behind(self, cam: &Camera, previous: Option<Trailer>) -> Self {
        let Some(t) = previous else {
            return self;
        };
        let f = Frame::new(t.kind);
        Self {
            body: Body {
                at: t.at,
                heading: t.heading,
                radius: Trailer::shape(t.kind).0,
                ..self.body
            },
            world: suspension(cam, t, f, f.axle).0,
            anchor: Vec3::new(-f.axle, f.radius * 2.39, f.track * 0.36),
            ..self
        }
    }
}

fn smooth(t: f32, a: f32, b: f32) -> f32 {
    let f = ((t - a) / (b - a)).clamp(0., 1.);
    f * f * (3. - 2. * f)
}
struct Lift {
    height: f32,
    approach: f32,
    stands: f32,
    bar: f32,
    lock: f32,
}
fn lift(f: Frame, stage: f32) -> Lift {
    let up = smooth(stage, 0., 12.);
    let down = smooth(stage, 24., 30.);
    Lift {
        height: 0.018 + (f.deck() - 0.018) * up + f.radius * 0.206 * (up - down),
        approach: f.run_in() * (1. - smooth(stage, 10., 24.)),
        stands: 1. - smooth(stage, 30., 39.),
        bar: smooth(stage, 23., 39.),
        lock: smooth(stage, 38., 44.),
    }
}

pub(super) fn shaft(g: &mut Gpu, a: Vec3, b: Vec3, r: f32, fine: bool) {
    let v = b - a;
    if v.length_squared() < 1e-6 {
        return;
    }
    let m = Mat4::from_scale_rotation_translation(
        Vec3::new(v.length(), r, r),
        Quat::from_rotation_arc(Vec3::X, v.normalize()),
        a,
    );
    g.draw(&Key::Shaft(fine), m, Vec3::ONE, 0., 1.);
}
pub(super) fn pin(g: &mut Gpu, at: Vec3, r: f32, fine: bool) {
    let m = Mat4::from_scale_rotation_translation(Vec3::splat(r), Quat::from_rotation_x(-FRAC_PI_2), at);
    g.draw(&Key::Pin(fine), m, Vec3::ONE, 0., 1.);
}

// Sample all four tyre contacts. This accounts for a cross-slope as
// well as a grade. The fork absorbs the residual height of each corner.
pub(super) fn suspension(cam: &Camera, t: Trailer, f: Frame, span: f32) -> (Mat4, [f32; 4]) {
    let yaw = t.heading as f32 * RAD;
    let forward = Vec2::from_angle(yaw);
    let at = cam.world(t.at, 0.);
    let contact = CORNERS.map(|(x, z)| {
        let d = forward.rotate(Vec2::new(x * span, z * f.track)) * 1000.;
        let p = t.at.offset(d.x.round() as i64, d.y.round() as i64);
        cam.map.ground(p) as f32 * 0.001
    });
    let [fl, fr, rl, rr] = contact;
    let mut origin = at;
    origin.y = (fl + fr + rl + rr) * 0.25;
    let pitch = (fl + fr - rl - rr).atan2(4. * span);
    let roll = (fl + rl - fr - rr).atan2(4. * f.track);
    let bed = Mat4::from_translation(origin)
        * Mat4::from_rotation_y(-yaw)
        * Mat4::from_rotation_x(roll)
        * Mat4::from_rotation_z(pitch);
    let travel = std::array::from_fn(|i| {
        let (x, z) = CORNERS[i];
        let base = bed.transform_point3(Vec3::new(x * span, 0., z * f.track));
        (contact[i] - base.y).clamp(-f.radius * 0.21, f.radius * 0.119)
    });
    (bed, travel)
}

// The same suspension geometry is used under a parked and an airborne load.
// An unhitched trolley has no drawbar projecting toward its departed tractor.
pub(super) fn standing() -> Pose {
    Pose::new(ATTACH)
}

pub(super) fn parked(
    g: &mut Gpu,
    cam: &Camera,
    mut tow: Tow,
    trailer: Trailer,
    previous: Option<Trailer>,
    pose: Pose,
    carry: Option<Mat4>,
) {
    tow = tow.behind(cam, previous);
    draw(
        g,
        cam,
        tow,
        trailer,
        pose,
        if previous.is_none() || carry.is_some() {
            1.
        } else {
            0.
        },
        carry,
    );
}

pub(super) fn loose(g: &mut Gpu, cam: &Camera, v: &w22_protocol::state::View, trailer: Trailer, tier: u8) {
    let tow = Tow {
        body: v.center,
        world: Mat4::IDENTITY,
        anchor: Vec3::ZERO,
        tier,
        tick: v.tick as f32,
        reduced: true,
    };
    parked(g, cam, tow, trailer, None, standing(), None);
}
fn draw(g: &mut Gpu, cam: &Camera, t: Tow, trailer: Trailer, pose: Pose, release: f32, carry: Option<Mat4>) {
    let f = Frame::new(trailer.kind);
    let r = f.radius;
    let ppm = cam.scale * 1000.;
    let fine = t.tier > 0 && ppm * r >= 13.;
    let paint = paint(t.body.paint);
    let mut spec = lift(f, pose.stage);
    spec.lock = (spec.lock - release * 2.9).max(0.);
    spec.bar = (spec.bar - (release - 0.18).max(0.) / 0.82).max(0.);
    let sockets = super::mesh::bogie::seats(trailer.kind, t.tier);
    let span = f.axle + spec.approach;
    let (ground, travel) = suspension(cam, trailer, f, span);
    let bed = carry.unwrap_or(ground);
    let local = |x, y, z| bed.transform_point3(Vec3::new(x, y, z));
    let frame = bed * Mat4::from_translation(Vec3::Y * spec.height);
    if carry.is_none() {
        motion::contact(
            g,
            bed * Mat4::from_translation(Vec3::Y * 0.026),
            f.half * 1.67,
            f.half_width * 1.84,
            0.65,
        );
    }
    g.draw(&Key::model(trailer.kind.key(), t.tier), frame, paint, 0., 1.);

    // Independent jacks hold the load clear until the two saddles seat.
    if spec.stands > 0. {
        for s in &sockets[4..] {
            let mount = local(s.x, spec.height + s.y, s.z);
            let foot = local(s.x, (1. - spec.stands) * (spec.height + s.y), s.z);
            pin(g, mount, r * 0.198, fine);
            shaft(g, mount, foot, r * 0.18, fine);
            let base = Mat4::from_translation(foot + Vec3::Y * 0.027)
                * Mat4::from_scale(Vec3::new(r * 0.82, 0.054, r * 0.73));
            g.draw(&Key::Cube, base, Vec3::new(0.39, 0.237, 0.095), 6., 1.);
        }
    }

    // The saddle pistons rise only after both trucks clear the edges.
    // They first meet the load, then the temporary jacks can withdraw.
    let extend = smooth(pose.stage, 24., 30.);
    if extend > 0. {
        for s in &sockets[..4] {
            if s.y < 0.003 {
                continue;
            }
            let bottom = local(s.x, f.deck() - r * 0.087, s.z);
            let above = local(s.x, f.deck() + s.y * extend, s.z);
            let mut radius = (r * 0.291).min(s.y * 1.52).max(r * 0.152);
            if s.y > r * 0.46 {
                let bracket = local(s.x * 0.956, f.deck() - r * 0.036, s.z * 0.78);
                shaft(g, bracket, above, r * 0.119, fine);
                radius = r * 0.237;
            }
            shaft(g, bottom, above, radius, fine);
            let pad = Mat4::from_translation(above)
                * Mat4::from_quat(Quat::from_rotation_x(-FRAC_PI_2))
                * Mat4::from_scale(Vec3::new(radius * 1.31, radius * 1.31, 0.009));
            g.draw(&Key::Pin(fine), pad, Vec3::ONE, 0., 1.);
        }
    }

    for sign in [-1., 1.] {
        let subframe = bed * Mat4::from_translation(Vec3::X * (span * sign));
        g.draw(&Key::Crossmember(trailer.kind, fine), subframe, paint, 0., 1.);
        if pose.stage > 24. {
            // The centre rails lock after the front and rear loaders
            // line up. They retract under the brackets while apart.
            let p = smooth(pose.stage, 24., 31.);
            let a = local(-span, 2.38 * r, f.track * sign * 0.344);
            let b = local(span, 2.38 * r, f.track * sign * 0.344);
            shaft(g, a, a.lerp(b, 0.505 * p), r * 0.146, fine);
            shaft(g, b, b.lerp(a, 0.505 * p), r * 0.146, fine);
        }
    }
    for (i, (x, z)) in CORNERS.into_iter().enumerate() {
        let wheel = pose.tires[i];
        let roll = wheel.roll + x * spec.approach / r;
        let wheel_space = bed
            * Mat4::from_translation(Vec3::new(x * span, r + travel[i], z * f.track))
            * Mat4::from_rotation_y(-wheel.steer);
        if ppm * r >= 3.5 {
            g.draw(
                &Key::Fork(fine),
                wheel_space * Mat4::from_scale(Vec3::splat(r)),
                paint,
                0.,
                1.,
            );
            if fine && carry.is_none() {
                motion::contact(
                    g,
                    wheel_space * Mat4::from_translation(Vec3::Y * (0.024 - r)),
                    r * 1.74,
                    r * 1.1,
                    0.77,
                );
            }
        }
        let spin = wheel_space * Mat4::from_rotation_z(-roll) * Mat4::from_scale(Vec3::splat(r));
        g.draw(&Key::Wheel(fine), spin, paint, 0., 1.);
    }

    if release >= 1. {
        return;
    }
    // The true pivot is one collision radius aft of the unit. Extending
    // shoulders, long booms and add-on tools cannot move this connection.
    let hitch = offset_at(t.body.at, t.body.heading, -t.body.radius);
    let y = t.anchor.y.clamp(0.21, 0.627);
    let hinge = cam.world(hitch, y * 1000.);
    let size = r.clamp(0.136, 0.25);
    for side in [-1., 1.] {
        let source = t
            .world
            .transform_point3(Vec3::new(t.anchor.x, t.anchor.y, side * t.anchor.z));
        shaft(
            g,
            source,
            source.lerp(hinge, 1. - smooth(release, 0.82, 1.)),
            size * 0.236,
            fine,
        );
    }
    pin(g, hinge, size * 0.554 * (1. - smooth(release, 0.82, 1.)), fine);
    if spec.bar > 0. {
        let a = local(span, 2.36 * r, 0.);
        let head = local(f.half + 0.365, 2.26 * r, 0.);
        let nose = a.lerp(head, (spec.bar * 1.67).min(1.));
        for side in [-1., 1.] {
            let socket = local(span, 2.385 * r, side * f.track * 0.72);
            shaft(
                g,
                socket,
                socket.lerp(nose, (spec.bar * 1.93).min(1.)),
                size * 0.168,
                fine,
            );
        }
        let end = nose.lerp(hinge, ((spec.bar - 0.44) / 0.56).clamp(0., 1.));
        shaft(g, nose, end, size * 0.285, fine);
        pin(g, nose, size * 0.39, fine);
        if spec.bar >= 0.44 {
            let collar = end + Vec3::Y * size * (0.24 + 0.68 * (1. - spec.lock));
            pin(g, collar, size * 0.42, fine);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use w22_protocol::{catalog::Part::*, math::pt};
    fn trailer(x: i64, heading: i64) -> Trailer {
        Trailer {
            kind: HullM,
            at: pt(x, 0),
            heading,
        }
    }
    #[test]
    fn only_the_last_coupler_leaves_and_heading_wrap_interpolates_for_every_wagon() {
        let mut wheels = Trolleys::default();
        let body = Body {
            trailer: Some(trailer(0, 35900)),
            ..Body::center(0)
        };
        let row = [trailer(-5200, 35900), trailer(-10400, 35900)];
        wheels.observe(body, &row, 120, None);
        let mut next = body;
        next.trailer = Some(trailer(148, 100));
        wheels.observe(next, &[trailer(-5052, 100)], 126, None);
        // The departed dolly is still available for the receiver's snapshot.
        let tail = wheels.snapshot(body.id, 2);
        assert_eq!(tail.stage, ATTACH);
        wheels.finish(126);
        let mid: Vec<_> = wheels.train(body.id).map(|m| m.trailer(123.)).collect();
        assert_eq!(mid, vec![trailer(74, 0), trailer(-5126, 0)]);
        wheels.finish(132);
        assert_eq!(wheels.train(body.id).count(), 0);
    }
    #[test]
    fn trailer_wheels_stop_reverse_and_rotate_without_a_half_turn_flip() {
        let start = trailer(0, 0);
        let mut m = Motion::new(start, 180, None);
        let r = Frame::new(HullM).radius;
        m.advance(trailer(320, 0), 186);
        for w in m.sample(183.).tires {
            assert!(w.steer.abs() < 1e-5 && (w.roll * r - 0.16).abs() < 1e-5);
        }
        m.advance(trailer(320, 0), 192);
        let stopped = m.sample(192.);
        m.advance(start, 198);
        for (i, w) in m.sample(198.).tires.iter().enumerate() {
            assert!((stopped.tires[i].roll * r - 0.32).abs() < 1e-5);
            assert!(w.steer.abs() < 1e-5 && w.roll.abs() < 1e-5);
        }
    }
    #[test]
    fn tight_turn_and_heading_wrap_produce_opposite_travel_on_the_two_sides() {
        let a = trailer(0, 35900);
        let b = trailer(0, 100);
        let mut m = Motion::new(a, 42, None);
        m.advance(b, 48);
        let f = Frame::new(HullM);
        for (i, (x, z)) in CORNERS.into_iter().enumerate() {
            let wheel = m.to.tires[i];
            assert_eq!(wheel.roll.signum(), -z);
            assert!(wheel.steer.abs() <= FRAC_PI_2);
            let d = Vec2::from_angle(wheel.steer) * wheel.roll * f.radius;
            let p = Vec2::new(f.axle * x, f.track * z);
            let chord = Vec2::from_angle(100. * RAD).rotate(p) - Vec2::from_angle(-100. * RAD).rotate(p);
            assert!((d - chord).length() < 1e-5);
        }
    }
    #[test]
    fn early_update_keeps_the_dolly_and_wheels_on_the_same_clock() {
        let mut m = Motion::new(trailer(0, 35900), 120, None);
        m.advance(trailer(120, 100), 126);
        let half = m.sample(123.);
        m.advance(trailer(220, 100), 132);
        assert_eq!(m.trailer(123.), trailer(60, 0));
        assert_eq!(m.trailer(126.), trailer(120, 100));
        assert_eq!(m.trailer(129.), trailer(170, 100));
        assert_eq!(m.trailer(163.), trailer(220, 100));
        for (a, b) in m.sample(123.).tires.iter().zip(half.tires) {
            assert_eq!(a.roll, b.roll);
            assert_eq!(a.steer, b.steer);
        }
    }
    #[test]
    fn attach_closes_before_motion_and_does_not_repeat_on_a_fresh_sighting() {
        let a = trailer(0, 2250);
        let mut m = Motion::new(a, 306, Some(305));
        assert_eq!(m.sample(305.).stage, 0.);
        m.advance(a, 312);
        assert!(m.sample(310.).stage < 10.);
        m.advance(trailer(325, 2091), 318);
        assert_eq!(m.sample(318.).stage, ATTACH);
        assert_eq!(Motion::new(a, 1140, None).sample(1138.).stage, ATTACH);
    }
    #[test]
    fn all_towable_loads_leave_room_for_the_two_saddles_and_castors() {
        for kind in [
            HullXs,
            HullS,
            HullM,
            HullL,
            GunHeavy,
            ConveyorComponents,
            BridgeCrane,
            Art,
            Press,
        ] {
            let f = Frame::new(kind);
            assert!(kind.spec().tow && f.axle > 1.17 * f.radius && f.track > 1.17 * f.radius);
            let rest = lift(f, ATTACH);
            assert_eq!(rest.lock, 1.);
            assert_eq!(rest.approach, 0.);
            assert_eq!(rest.stands, 0.);
            assert!((rest.height - f.deck()).abs() < 1e-6);
            for j in 0..=440 {
                let t = j as f32 * 0.1;
                let k = lift(f, t);
                let front = f.axle + k.approach;
                let available = 1.15 - (front + 1.06 * f.radius - f.half);
                assert!(available > 0.27);
                if front - f.radius < f.half {
                    assert!(k.height + 1e-5 >= f.deck(), "{kind:?} {t} {:?}", k.height);
                }
                if k.stands < 1. {
                    assert_eq!(k.approach, 0.);
                }
                assert!(k.lock <= k.bar);
            }
        }
    }
}
