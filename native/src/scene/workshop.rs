//! Visible equipment is driven from each lane's own build clock. The
//! presentation never reserves an exit or completes an order itself.
use super::{gpu::Gpu, mesh::Key};
use glam::{Mat4, Vec3, Vec4};
pub(super) const CONVEYOR_X: f32 = -4.798_808_6;
use w22_protocol::{
    math::HZ,
    orders::Op,
    state::Line,
    terrain::{BAY_LIMIT, BAY_PITCH, TRANSFER_TICKS},
};

#[derive(Clone, Copy, Default)]
pub(super) struct Bay {
    in_use: bool,
    blocked: bool,
    raised: f32,
}

fn ramp(t: f32, start: f32, end: f32) -> f32 {
    let v = ((t - start) / (end - start)).clamp(0., 1.);
    v * v * (3. - 2. * v)
}
impl Bay {
    pub fn own(line: &Line, tick: i64, frame: f32) -> Self {
        if let Some(job) = &line.job {
            let build = job.op == Op::Build;
            let left = job.remaining as f32
                + if job.blocked {
                    0.
                } else {
                    (tick as f32 - frame).max(0.)
                };
            Self {
                in_use: !job.blocked && (!build || left > TRANSFER_TICKS as f32),
                blocked: job.blocked,
                raised: if build { Self::opening(left) } else { 0. },
            }
        } else {
            // The empty carriage is still returning after a launch.
            Self {
                raised: ramp(line.until as f32 - frame, 6., 39.),
                ..Default::default()
            }
        }
    }
    fn opening(left: f32) -> f32 {
        1. - ramp(left - TRANSFER_TICKS as f32, 0., 0.75 * HZ as f32)
    }
    // A visible building never reveals the opponent's production queue.
    pub fn observed(passing: bool) -> Self {
        Self {
            raised: if passing { 1. } else { 0. },
            ..Default::default()
        }
    }
}
fn lane(i: usize, n: usize) -> f32 {
    (i as f32 - 0.5 * (n - 1) as f32) * (BAY_PITCH as f32 / 1000.)
}
fn piece(g: &mut Gpu, root: Mat4, center: Vec3, size: Vec3, tint: Vec3) {
    g.draw(
        &Key::Cube,
        root * Mat4::from_scale_rotation_translation(size, glam::Quat::IDENTITY, center),
        tint,
        6.,
        1.,
    );
}
fn shutter(g: &mut Gpu, world: Mat4, bay: Bay, z: f32, lod: u8, time: f32) {
    let dark = Vec3::new(0.035, 0.058, 0.08);
    let lamp = if bay.blocked {
        Vec3::new(1.34 + 0.54 * (time * 8.).sin(), 0.054, 0.017)
    } else if bay.raised > 0.999 {
        Vec3::new(0.035, 1.08, 0.56)
    } else if bay.in_use || bay.raised > 0. {
        Vec3::new(1.05, 0.49, 0.023)
    } else {
        Vec3::new(0.18, 0.47, 0.65)
    };
    piece(
        g,
        world,
        Vec3::new(7.829, 4.992, z),
        Vec3::new(0.04, 0.079, 3.14),
        lamp,
    );
    if bay.raised >= 1. {
        return;
    }
    const TOP: f32 = 4.81;
    const BASE: f32 = 0.18;
    let floor = BASE + (TOP - BASE) * bay.raised;
    let count = if lod == 0 { 6 } else { 13 };
    let pitch = (TOP - BASE) / count as f32;
    // Rigid slats disappear behind the lintel one at a time. Only the
    // exposed portion of the final slat is drawn.
    for i in 0..count {
        let bottom = floor + pitch * i as f32;
        let height = (TOP - bottom).min(pitch) - 0.025;
        if height <= 0. {
            break;
        }
        let color = if i == 0 {
            dark
        } else if i % 2 == 0 {
            Vec3::new(0.14, 0.18, 0.21)
        } else {
            Vec3::new(0.18, 0.22, 0.26)
        };
        let at = Vec3::new(7.19, bottom + height * 0.5, z);
        piece(g, world, at, Vec3::new(0.123, height, 5.78), color);
        if i == 0 && lod > 0 && height > 0.155 {
            for j in -2..=2 {
                let mark = at + Vec3::new(0.067, 0., j as f32 * 1.017);
                piece(
                    g,
                    world,
                    mark,
                    Vec3::new(0.021, 0.111, 0.56),
                    Vec3::new(0.9, 0.42, 0.033),
                );
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Hall {
    initialized: bool,
    carriage: f32,
    roof: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Lift {
    bridge: f32,
    cargo_x: f32,
    cargo_y: f32,
    cables: f32,
}
impl Lift {
    fn at(f: f32) -> Self {
        let take = ramp(f, 0.19, 0.26);
        let rise = ramp(f, 0.28, 0.39);
        let travel = ramp(f, 0.39, 0.56);
        let place = ramp(f, 0.57, 0.7);
        let release = ramp(f, 0.71, 0.83);
        let back = ramp(f, 0.84, 1.);
        Self {
            bridge: 2.55 * (travel - back),
            cargo_x: 2.55 * travel,
            cargo_y: 1.15 * rise - 2.0 * place,
            cables: 1.37 * take - 1.15 * rise + 2. * place - 2.22 * release,
        }
    }
}

// The geometric origin of the belt is taken from the imported Transfer node.
// Both sides of the gantry use this same origin, including the wire extensions.
#[derive(Clone, Copy, Debug, Default)]
struct Motion {
    lift: Lift,
    slide: f32,
    sink: f32,
    loaded: bool,
    open: f32,
}

impl Motion {
    fn at(f: f32, busy: bool) -> Self {
        if !busy {
            return Self {
                open: 1.,
                ..Default::default()
            };
        }
        let loading = ramp(f, 0.912, 1.);
        let sink = ramp(f, 0.786, 0.91);
        let mut lift = Lift::at(f);
        if f > 0.912 {
            // The previous package is already below the receiver. The next one
            // slides out of storage onto the same transfer carriage.
            lift.cargo_x = -1.52 * (1. - loading);
            lift.cargo_y = 0.;
        }
        Self {
            lift,
            slide: ramp(f, 0., 0.18),
            sink: if f > 0.912 { 0. } else { 1.25 * sink },
            loaded: !(0.91..=0.912).contains(&f),
            open: 1. - ramp(f, 0.245, 0.277) + ramp(f, 0.695, 0.734),
        }
    }
}

fn next_station(bays: &[Bay], index: usize) -> Option<f32> {
    let mut list = [0.; BAY_LIMIT];
    let mut count = 0;
    for (i, bay) in bays.iter().enumerate() {
        if bay.in_use {
            list[count] = lane(i, bays.len());
            count += 1;
        }
    }
    match count {
        0 => None,
        1 => Some(list[0]),
        n => {
            // A return pass avoids a jump from bay five directly to bay one.
            let span = 2 * (n - 1);
            let j = index % span;
            Some(list[j.min(span - j)])
        }
    }
}

fn cables(g: &mut Gpu, world: Mat4, x: f32, z: f32, m: Motion, lod: u8) {
    let len = m.lift.cables.max(0.);
    let stroke = Vec3::new(0.055, 0.075, 0.096);
    let yellow = Vec3::new(0.84, 0.4, 0.049);
    const TOP: f32 = 3.56;
    if len > 0.013 {
        for side in [-1., 1.] {
            piece(
                g,
                world,
                Vec3::new(x + side * 0.195, TOP - len * 0.5, z),
                Vec3::new(0.047, len, 0.047),
                stroke,
            );
        }
    }
    piece(
        g,
        world,
        Vec3::new(x, TOP - len - 0.064, z),
        Vec3::new(0.774, 0.132, 1.357),
        yellow,
    );
    if lod > 0 {
        for side in [-1., 1.] {
            piece(
                g,
                world,
                Vec3::new(x, TOP - len - 0.183, z + side * (0.623 + m.open * 0.114)),
                Vec3::new(0.512, 0.302, 0.068),
                stroke,
            );
        }
    }
}

impl Hall {
    pub fn draw(
        &mut self,
        g: &mut Gpu,
        world: Mat4,
        tint: Vec3,
        lod: u8,
        bays: &[Bay],
        time: f32,
        dt: f32,
        opened: bool,
    ) {
        let n = bays.len();
        if !(1..=BAY_LIMIT).contains(&n) {
            return;
        }
        let id = if n == 1 {
            "workshop".into()
        } else {
            format!("workshop-{n}")
        };
        let cycle = (time / 6.5).max(0.);
        let start = cycle.floor() as usize;
        let f = cycle.fract();
        let wanted = next_station(bays, start);
        let motion = Motion::at(f, wanted.is_some());
        let target = if let Some(z) = wanted {
            let from = next_station(bays, start.saturating_sub(1)).unwrap_or(z);
            from + (z - from) * motion.slide
        } else {
            0.
        };
        // A newly added/cancelled line can change the set of destinations
        // between two frames. Keep the trolley and the load on one carriage.
        let distance = (dt * 20.).max(0.);
        if !self.initialized {
            self.carriage = target;
            self.initialized = true;
        }
        self.carriage += (target - self.carriage).clamp(-distance, distance);
        self.roof += (opened as u8 as f32 - self.roof) * (1. - (-dt * 10.).exp());
        let carriage = self.carriage;
        let lift = motion.lift;
        let mut belt_x = None;
        let mut bridge_x = None;
        let shown = g.articulate(&Key::model(&id, lod), world, tint, Vec4::Y, |node| {
            let shift = match node.name.as_str() {
                "Transfer" => {
                    belt_x = Some(node.local.w_axis.x);
                    Vec3::Z * carriage
                }
                "Payload" => {
                    if !motion.loaded {
                        return Mat4::ZERO;
                    }
                    Vec3::new(lift.cargo_x, lift.cargo_y - motion.sink, carriage)
                }
                "Gantry" => {
                    let x = belt_x.unwrap_or(CONVEYOR_X) + lift.bridge;
                    bridge_x = Some(x);
                    Vec3::X * (x - node.local.w_axis.x)
                }
                "Hoist" => Vec3::Z * carriage,
                "Roof" if self.roof > 0.95 => return Mat4::ZERO,
                "Roof" => Vec3::Y * (self.roof * 1.58),
                _ => Vec3::ZERO,
            };
            Mat4::from_translation(shift) * node.local
        });
        if !shown {
            return;
        }
        if let Some(x) = bridge_x {
            cables(g, world, x, carriage, motion, lod);
        }
        for (i, bay) in bays.iter().enumerate() {
            let z = lane(i, n);
            shutter(g, world, *bay, z, lod, time);
            if let Some(x) = belt_x {
                // Top of the receiver meets the underside of the package.
                piece(
                    g,
                    world,
                    Vec3::new(x + 2.55, 0.24, z),
                    Vec3::new(1.235, 0.135, 1.444),
                    Vec3::new(0.061, 0.084, 0.104),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use w22_protocol::{state::Job, terrain::Workshop};
    fn build(left: i64, blocked: bool) -> Line {
        Line {
            until: 0,
            job: Some(Job {
                id: 1,
                op: Op::Build,
                items: vec![],
                name: String::new(),
                kind: None,
                hull: None,
                metal: 0,
                electronics: 0,
                total: 1800,
                remaining: left,
                blocked,
            }),
        }
    }
    #[test]
    fn individual_doors_follow_their_own_orders() {
        let mut other = build(1, false);
        other.job.as_mut().unwrap().op = Op::Make;
        let idle = Bay::own(&Line::default(), 0, 0.);
        let assembling = Bay::own(&build(700, false), 0, 0.);
        let producing = Bay::own(&other, 0, 0.);
        let held = Bay::own(&build(1, true), 0, 0.);
        let departing = Bay::own(&build(TRANSFER_TICKS, false), 0, 0.);
        assert!(!idle.in_use && idle.raised == 0.);
        assert!(assembling.in_use && producing.in_use);
        assert!(assembling.raised == 0. && producing.raised == 0.);
        assert!(held.blocked && held.raised == 1. && !held.in_use);
        assert_eq!(departing.raised, 1.);
        assert!(!departing.blocked && !departing.in_use);
        assert_eq!(Bay::observed(false).raised, 0.);
        assert_eq!(Bay::observed(true).raised, 1.);
    }
    #[test]
    fn departure_and_empty_return_have_no_gate_jump() {
        let mut prev = 0.;
        for left in (0..=TRANSFER_TICKS + 45).rev() {
            let h = Bay::opening(left as f32);
            assert!(h >= prev);
            if left <= TRANSFER_TICKS {
                assert_eq!(h, 1.);
            }
            prev = h;
        }
        let line = Line { until: 45, job: None };
        for tick in 0..=45 {
            let h = Bay::own(&line, tick, tick as f32).raised;
            assert!(h <= prev && h >= 0.);
            prev = h;
        }
        assert_eq!(prev, 0.);
    }
    #[test]
    fn lift_stays_in_contact_while_crossing_the_aisle() {
        let parked = Motion::at(0.52, false);
        assert!(!parked.loaded && parked.lift.cables == 0.);
        for tick in 28..=69 {
            let m = Motion::at(tick as f32 / 100., true);
            assert!(m.loaded);
            assert!((m.lift.bridge - m.lift.cargo_x).abs() < 0.0001);
            let underside = 3.56 - m.lift.cables - 0.13;
            let surface = 1.617 + 0.4384 + m.lift.cargo_y;
            assert!((underside - surface).abs() < 0.006);
        }
        let ready = Motion::at(1., true);
        assert!(ready.lift.bridge.abs() < 0.0001 && ready.lift.cables.abs() < 0.0001);
        assert!(ready.lift.cargo_x.abs() < 0.0001 && ready.lift.cargo_y.abs() < 0.0001);
    }
    #[test]
    fn mirrored_bays_face_the_correct_gate() {
        for n in 1..=BAY_LIMIT {
            for side in 0..4 {
                let w = Workshop::new(side, n);
                let mut orders = vec![Bay::default(); n];
                for index in 0..n {
                    let i = if w.sx * w.sy < 0 { n - 1 - index } else { index };
                    let at = lane(i, n);
                    let x = w.hall.at.x + w.sy * (1000. * at).round() as i64;
                    assert_eq!(x, w.lanes[index].gate.x);
                    assert_eq!(x, w.lanes[index].exit.x);
                    orders[i].in_use = true;
                    assert_eq!(next_station(&orders, 42), Some(at));
                    orders[i].in_use = false;
                }
                assert_eq!(next_station(&orders, 42), None);
            }
        }
        let active = [Bay {
            in_use: true,
            ..Default::default()
        }; 5];
        for (i, j) in [0, 1, 2, 3, 4, 3, 2, 1, 0].into_iter().enumerate() {
            assert_eq!(next_station(&active, i), Some(lane(j, 5)));
        }
    }
}
