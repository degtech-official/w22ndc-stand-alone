//! Visible equipment is driven from each lane's own build clock. The
//! presentation never reserves an exit or completes an order itself.
use super::{gpu::Gpu, mesh::Key};
use glam::{Mat4, Vec3, Vec4};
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
    const SIGNAL_LENGTH_MM: f32 = 3_140.;
    piece(
        g,
        world,
        Vec3::new(7.829, 4.992, z),
        Vec3::new(0.04, 0.079, SIGNAL_LENGTH_MM / 1000.),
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
        let cycle = (time / 4.8).max(0.);
        let start = cycle.floor() as usize;
        let f = cycle.fract();
        let wanted = next_station(bays, start);
        let target = wanted.map_or(0., |z| {
            let from = next_station(bays, start.saturating_sub(1)).unwrap_or(z);
            from + (z - from) * ramp(f, 0.06, 0.72)
        });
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
        // The pallet stays on the cross-belt. At each occupied station
        // it rolls into the shelf behind the belt and a new one feeds in.
        let return_slide = ramp(f, 0.72, 0.898) - ramp(f, 0.906, 1.0);
        let shown = g.articulate(&Key::model(&id, lod), world, tint, Vec4::Y, |node| {
            let shift = match node.name.as_str() {
                "Transfer" => Vec3::Z * carriage,
                "Payload" => {
                    if wanted.is_none() || (0.898..0.906).contains(&f) {
                        return Mat4::ZERO;
                    }
                    Vec3::new(-1.782 * return_slide, 0., carriage)
                }
                "Roof" if self.roof > 0.95 => return Mat4::ZERO,
                "Roof" => Vec3::Y * (self.roof * 1.58),
                _ => Vec3::ZERO,
            };
            Mat4::from_translation(shift) * node.local
        });
        if !shown {
            return;
        }
        for (i, bay) in bays.iter().enumerate() {
            let z = lane(i, n);
            shutter(g, world, *bay, z, lod, time);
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
                automatic: false,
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
