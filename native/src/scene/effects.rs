use super::{
    camera::Camera,
    gpu::Gpu,
    motion::{GunOrigin, bar, spot},
};
use glam::{Mat4, Vec3, Vec4};
use std::collections::BTreeMap;
use w22_protocol::{
    catalog::Weapon,
    math::Id,
    state::{EffectKind, View},
};

const GOLD: Vec3 = Vec3::new(1., 0.683, 0.206);
const ORANGE: Vec3 = Vec3::new(1., 0.326, 0.082);
const WHITE: Vec3 = Vec3::new(1., 0.951, 0.779);

fn halo(g: &mut Gpu, p: Vec3, r: f32, c: Vec3, alpha: f32) {
    let shift = Mat4::from_translation(p);
    spot(g, shift, [r, r], c, alpha);
    spot(g, shift * Mat4::from_rotation_x(1.13), [r, r], c, alpha * 0.84);
}
pub fn spark(g: &mut Gpu, at: Vec3, time: f32, id: Id, scale: f32, count: usize) {
    let phase = id as f32 * 0.643;
    for i in 0..count {
        let angle = i as f32 * 2.399 + phase;
        let f = (time * 2.69 + i as f32 * 0.233).fract();
        let delta = Vec3::new(angle.cos(), 1.72 - f * 2.65, angle.sin()) * scale;
        let p = at + delta * f;
        bar(g, p, p + delta * 0.17, 0.038 * scale, GOLD, 0.94 * (1. - f), true);
    }
    halo(g, at, scale * 0.85, ORANGE, 0.58);
}
pub fn draw(
    g: &mut Gpu,
    cam: &Camera,
    v: &View,
    tick: f32,
    sources: &BTreeMap<(Id, usize), GunOrigin>,
    level: u8,
    reduced: bool,
) -> Vec4 {
    let mut flash = Vec4::ZERO;
    let ppm = (cam.scale * 1000.).max(1.);
    for event in &v.effects {
        let t = tick - event.tick as f32;
        if t < 0. {
            continue;
        }
        let mut at = cam.world(event.at, 0.);
        if event.start_z != 0 {
            at.y = event.start_z as f32 * 0.001;
        }
        let intensity = match event.kind {
            EffectKind::Shot => {
                let artillery = event.weapon == Some(Weapon::Art);
                let duration = event.flight.max(1) as f32;
                if t > duration.max(5.) {
                    continue;
                }
                let muzzle = sources
                    .get(&(event.source, event.station.max(1)))
                    .map_or(at, |p| p.muzzle);
                let mut end = cam.world(event.end, 0.);
                end.y = event.end_z as f32 * 0.001;
                if t <= duration {
                    let a = (t / duration).clamp(0., 1.);
                    let origin = muzzle.lerp(at, (t / 3.).min(1.));
                    let arc = if artillery {
                        origin.distance(end) * 0.26
                    } else {
                        0.
                    };
                    let trajectory = |n: f32| origin.lerp(end, n) + Vec3::Y * arc * (4. * n * (1. - n));
                    let head = trajectory(a);
                    let tail = trajectory(((t - if artillery { 5. } else { 1.6 }) / duration).clamp(0., 1.));
                    if artillery {
                        let size = (3.0 / ppm).max(0.19);
                        halo(g, head, size * 2.7, ORANGE, 0.82);
                        if !reduced && level > 0 {
                            for i in 1..=9 {
                                let f = i as f32 / 10.;
                                let dt = t - 5. - f * 21.;
                                if dt < 0. {
                                    break;
                                }
                                let here = trajectory(dt / duration);
                                let next = trajectory(((dt + 2.2) / duration).min(1.));
                                bar(g, here, next, size * (0.5 + f), GOLD, (1. - f) * 0.46, true);
                            }
                        }
                    }
                    let radius = (1.68 / ppm).max(0.055);
                    bar(g, tail, head, radius, GOLD, 0.97, true);
                    halo(g, head, 0.22 + radius * 2.7, WHITE, 0.85);
                }
                at = muzzle;
                let strength = (1. - t / if artillery { 15. } else { 5. }).max(0.);
                if artillery && strength > 0. {
                    halo(g, muzzle, (2.3 + 6. / ppm) * strength, ORANGE, 0.82);
                }
                if strength > 0. {
                    halo(g, muzzle, (0.77 + 2.56 / ppm) * strength, WHITE, 0.95)
                }
                strength * 7.
            }
            EffectKind::Hit | EffectKind::Detonation | EffectKind::Burst | EffectKind::Miss => {
                let burst = matches!(event.kind, EffectKind::Burst | EffectKind::Detonation);
                let miss = event.kind == EffectKind::Miss;
                if event.kind == EffectKind::Detonation
                    && event.station > 1
                    && let Some(origin) = sources.get(&(event.hit, event.station))
                {
                    at = origin.bearing;
                }
                let f = t / if burst { 52. } else { 18. };
                if f >= 1. || !cam.contains(event.at, 19000) {
                    continue;
                }
                let scale = if event.kind == EffectKind::Detonation {
                    0.96
                } else if burst {
                    2.84
                } else if miss {
                    0.62
                } else {
                    1.16
                };
                let radius = (0.6 + f * 2.47) * scale;
                halo(
                    g,
                    at,
                    radius,
                    if miss { Vec3::splat(0.67) } else { ORANGE },
                    0.84 * (1. - f),
                );
                if !miss {
                    halo(g, at, scale * 0.76, WHITE, 1. - f)
                }
                if level > 0 && !reduced && !cam.icons {
                    if !miss && f < 0.7 {
                        spark(g, at, t / 60., event.id, scale, if level == 1 { 5 } else { 16 })
                    }
                    for i in 0..(2 * level) {
                        let a = i as f32 * 2.4 + event.id as f32;
                        let p = at + Vec3::new(a.sin(), 1.12, a.cos()) * scale * f;
                        halo(
                            g,
                            p,
                            scale * (0.47 + f * 0.87),
                            Vec3::new(0.22, 0.27, 0.30),
                            0.38 * (1. - f),
                        );
                    }
                }
                (1. - f).powi(3) * scale * 7.
            }
        };
        if !reduced && intensity > flash.w {
            flash = at.extend(intensity)
        }
    }
    flash
}

// A dropped pod must stay at the observed release point. Never attach the
// falling mesh to a moving craft or retain an unobserved enemy trajectory.
use super::{mesh::Key, paint};
use w22_protocol::{
    catalog::Part,
    math::{BATCH, HZ},
    state::{Body, TaskKind, Unit, Wait},
};

#[derive(Default)]
pub struct Payloads {
    side: usize,
    seed: String,
    tick: Option<i64>,
    loaded: BTreeMap<Id, Body>,
    drops: Vec<(Body, i64)>,
}
impl Payloads {
    pub fn sync(&mut self, v: &View) {
        let prior = self.tick.filter(|t| {
            self.seed == v.seed && self.side == v.side && (0..=BATCH * 2).contains(&(v.tick - *t))
        });
        if prior == Some(v.tick) {
            return;
        }
        if prior.is_none() {
            self.loaded.clear();
            self.drops.clear();
            self.seed.clone_from(&v.seed);
            self.side = v.side
        }
        let now = prior.unwrap_or(v.tick);
        self.drops.retain(|(b, t)| {
            v.tick - t <= 108 + BATCH && (b.side == v.side || v.contact(b.id).is_some_and(|c| c.visible))
        });
        let mut current = BTreeMap::new();
        let mut record = |b: Body, pod: bool, spent: bool| {
            if !b.air {
                return;
            }
            if pod {
                current.insert(b.id, b);
            } else if spent && let Some(&prev) = self.loaded.get(&b.id) {
                self.drops.push((prev, now));
            }
        };
        for u in &v.units {
            if u.linked {
                record(
                    u.body,
                    u.parts.iter().any(|k| k.kind == Part::Drop),
                    u.systems.dropped,
                )
            }
        }
        for c in &v.contacts {
            if c.visible {
                record(c.body, c.modules.contains(&Part::Drop), true)
            }
        }
        self.tick = Some(v.tick);
        self.loaded = current;
    }
    pub fn draw(&self, g: &mut Gpu, cam: &Camera, tick: f32, level: u8) {
        for (b, start) in &self.drops {
            let progress = (tick - *start as f32) / 108.;
            if !(0.0..1.0).contains(&progress) || !cam.contains(b.at, 24500) {
                continue;
            }
            let h = (1. - progress * progress) * b.lift.max(0) as f32;
            let at = cam.world(b.at, h + 110.);
            let model = Mat4::from_translation(at)
                * Mat4::from_rotation_y(-(b.heading as f32) * std::f32::consts::PI / 18000.)
                * Mat4::from_rotation_x(std::f32::consts::PI + 0.07 * (progress * 32.).sin());
            let side = paint(b.paint);
            g.articulate(&Key::model("drop", level.min(1)), model, side, Vec4::Y, |n| {
                if n.name == "Detent" { Mat4::ZERO } else { n.local }
            });
            halo(g, at, 0.24 + 2. / (cam.scale * 1000.).max(1.), ORANGE, 0.6);
            spot(
                g,
                Mat4::from_translation(cam.world(b.at, 33.)),
                [0.42, 0.42],
                Vec3::splat(0.018),
                0.64 * progress,
            );
        }
    }
}

pub fn systems(g: &mut Gpu, transform: Mat4, u: &Unit, tick: f32, level: u8, reduced: bool) {
    if !u.linked || u.body.hp <= 0 {
        return;
    }
    let at = transform.transform_point3(Vec3::ZERO);
    let elapsed = tick - (u.systems.flare_until - 5 * HZ) as f32;
    if u.systems.flare_until > 0 && (0.0..300.0).contains(&elapsed) {
        let t = elapsed / HZ as f32;
        let n = if reduced { 1 } else { 3 + 3 * level as usize };
        for i in 0..n {
            let f = (t * 0.92 + i as f32 / n as f32).fract();
            let sign = if i % 2 == 0 { 1. } else { -1. };
            let local = Vec3::new(
                -0.15 - 1.42 * f,
                0.28 + 0.54 * f - 0.8 * f * f,
                sign * (0.14 + f * 0.84),
            );
            let center = transform.transform_point3(local);
            halo(
                g,
                center,
                0.21 + 0.19 * f,
                if i % 3 == 0 { WHITE } else { GOLD },
                (1. - f).min((5. - t) * 2.),
            );
            if !reduced && level > 0 {
                bar(
                    g,
                    center,
                    center + transform.transform_vector3(Vec3::X * 0.17),
                    0.038,
                    ORANGE,
                    0.78 * (1. - f),
                    true,
                )
            }
        }
    }
    if u.systems.armed {
        let pulse = if reduced { 1. } else { (tick * 0.33).sin().abs() };
        halo(g, at + Vec3::Y * 0.41, 1.08, ORANGE, pulse * 0.75)
    }
    if level == 0 || reduced {
        return;
    }
    for t in &u.queue {
        if !t.running || t.wait != Wait::None || t.started < 0 {
            continue;
        }
        match t.kind {
            TaskKind::Repair
            | TaskKind::Service
            | TaskKind::Supply
            | TaskKind::Refit
            | TaskKind::SwapCpu
            | TaskKind::BoardSwap => {
                let tip = transform.transform_point3(Vec3::new(
                    u.body.radius as f32 * 0.00072,
                    u.body.height as f32 * 0.00068,
                    0.,
                ));
                spark(
                    g,
                    tip,
                    tick / HZ as f32,
                    u.body.id,
                    0.26 + u.body.radius as f32 * 0.00012,
                    2 + level as usize * 2,
                )
            }
            TaskKind::Pulse => {
                let fraction = ((tick - t.started as f32) / 299.).clamp(0., 1.);
                let center = at + Vec3::Y * 0.12;
                halo(g, center, 1.9 + fraction * 4.28, GOLD, 0.72 * fraction);
            }
            _ => {}
        }
    }
    let time = tick - (u.systems.next_pulse - 24 * HZ) as f32;
    if u.systems.next_pulse > 0 && (0.0..33.0).contains(&time) {
        let f = time / 33.;
        let n = if level == 1 { 16 } else { 32 };
        let radius = 1. + 17. * f.sqrt();
        let point = |i: usize| {
            let (s, c) = (i as f32 * std::f32::consts::TAU / n as f32).sin_cos();
            at + Vec3::new(radius * c, 0.15 + f * 0.36, radius * s)
        };
        for i in 0..n {
            bar(g, point(i), point(i + 1), 0.24, WHITE, 0.68 * (1. - f), true)
        }
    }
}
