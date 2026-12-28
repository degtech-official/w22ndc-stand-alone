//! Draw only effects in the local view. A projectile leaves its mounting once,
//! even when its carrier keeps turning, is destroyed or changes model detail.
use super::super::{
    camera::Camera,
    gpu::Gpu,
    mesh::Key,
    motion::{GunOrigin, bar},
};
use super::{GOLD, ORANGE, WHITE, halo};
use glam::{Mat4, Vec3, Vec4};
use std::collections::BTreeMap;
use w22_protocol::{
    catalog::Weapon,
    math::{HZ, Id},
    state::{Effect, EffectKind, View},
};

#[derive(Default)]
pub(in crate::scene) struct Barrage {
    side: usize,
    seed: String,
    tick: i64,
    starts: BTreeMap<Id, (i64, Vec3, Vec3)>,
    landings: BTreeMap<Id, Effect>,
}
#[derive(Clone, Copy)]
struct Bore {
    color: Vec3,
    scale: f32,
    delay: f32,
    trail: f32,
}
impl Bore {
    fn new(gun: Option<Weapon>) -> Self {
        let (color, scale, delay, trail) = match gun {
            Some(Weapon::Light) => (Vec3::new(1., 0.83, 0.42), 0.66, 4., 0.81),
            Some(Weapon::Aa) => (Vec3::new(0.52, 0.86, 1.), 0.86, 5., 1.15),
            Some(Weapon::Precision) => (Vec3::new(0.98, 0.89, 0.72), 0.90, 6., 2.8),
            Some(Weapon::Heavy) => (ORANGE, 1.31, 9., 2.1),
            Some(Weapon::Art) => (Vec3::new(1., 0.43, 0.11), 1.69, 13., 5.2),
            _ => (GOLD, 1., 6., 1.65),
        };
        Self {
            color,
            scale,
            delay,
            trail,
        }
    }
}
struct Shot {
    start: Vec3,
    end: Vec3,
    arc: f32,
    duration: f32,
}
impl Shot {
    fn new(start: Vec3, end: Vec3, art: bool, flight: i64) -> Self {
        Self {
            start,
            end,
            arc: if art { start.distance(end) * 0.26 } else { 0. },
            duration: flight.max(1) as f32,
        }
    }
    fn at(&self, t: f32) -> Vec3 {
        let phase = (t / self.duration).clamp(0., 1.);
        self.start.lerp(self.end, phase) + Vec3::Y * (self.arc * 4. * phase * (1. - phase))
    }
    fn direction(&self, t: f32) -> Vec3 {
        let d = self.at(t + 0.3) - self.at(t - 0.3);
        d.try_normalize().unwrap_or(Vec3::Y)
    }
}

// The rotating antenna projects slightly above the command centre's
// collision height. Keep the end of the tracer and its contact patch together.
fn roof(v: &View, id: Id) -> f32 {
    if id > 0 && id <= v.participants as Id {
        0.52
    } else {
        0.
    }
}
fn terminal(v: &View, e: &Effect) -> Vec3 {
    let mut end = Vec3::new(e.end.x as f32, e.end_z as f32, e.end.y as f32) * 0.001;
    if e.weapon == Some(Weapon::Art) {
        let centre = std::iter::once(&v.center)
            .chain(v.contacts.iter().filter(|c| c.visible).map(|c| &c.body))
            .find(|b| b.is_center() && b.at.dist(e.end) < b.radius);
        if let Some(b) = centre {
            // Centre of the aerial array, inner roof or outside gallery.
            let d = b.at.dist(e.end);
            end.y += if d < 2000 {
                6.92
            } else if d < 4630 {
                3.14
            } else {
                2.37
            };
        } else {
            end.y += 0.12;
        }
    } else {
        end.y += roof(v, e.hit);
    }
    end
}

struct Frame<'a> {
    g: &'a mut Gpu,
    cam: &'a Camera,
    detail: u8,
    reduced: bool,
    ppm: f32,
    flash: Vec4,
    budget: usize,
}
impl Frame<'_> {
    fn light(&mut self, p: Vec3, power: f32) {
        if !self.reduced && !self.cam.icons && power > self.flash.w {
            self.flash = p.extend(power)
        }
    }
    fn invest(&mut self, cost: usize) -> bool {
        if self.detail == 0 || self.budget < cost {
            return false;
        }
        self.budget -= cost;
        true
    }
    fn puff(&mut self, at: Vec3, size: f32, phase: f32, seed: f32, color: Vec3, alpha: f32) {
        let m = Mat4::from_translation(at)
            * Mat4::from_rotation_x(self.cam.cos.acos())
            * Mat4::from_rotation_y(seed)
            * Mat4::from_scale(Vec3::new(size, 1., size * 0.83));
        self.g
            .articulate(&Key::Plane, m, color, Vec4::new(4.21, alpha, phase, seed), |n| {
                n.local
            });
    }
    fn launch(&mut self, e: &Effect, elapsed: f32, shot: Shot, bore: Bore) {
        let Shot { duration, start, .. } = shot;
        let s = bore.scale;
        let f = (1. - elapsed / bore.delay).max(0.);
        let aim = shot.direction(0.);
        if f > 0. && self.cam.contains(e.at, 5200) {
            let r = (0.61 + 2.25 / self.ppm) * s;
            if !self.reduced {
                let peak = start + aim * (0.78 * s * f);
                halo(self.g, peak, r * (1. + f), bore.color, 0.72 * f);
                halo(self.g, start, r * f, WHITE, 0.91 * f);
                if self.invest(3) {
                    let side = aim.cross(Vec3::Y).normalize_or_zero();
                    bar(
                        self.g,
                        start,
                        peak + aim * s * f,
                        0.131 * s,
                        WHITE,
                        f * 0.96,
                        true,
                    );
                    for k in [-1., 1.] {
                        let end = start + (aim * 0.59 + side * 0.29 * k) * f * s;
                        bar(self.g, start, end, 0.071 * s, bore.color, 0.82 * f, true);
                    }
                }
            }
            self.light(start + aim * (0.39 * s), f * f * s * 4.25);
        }
        // Gas continues to drift after the mechanical recoil has settled.
        if elapsed < 25. * s && self.cam.contains(e.at, 5500) && self.invest(2) {
            let p = elapsed / (25. * s);
            let dir = Vec3::new(0.16, 0.79, 0.28);
            self.puff(
                start + (aim * 0.8 + dir) * (p * s),
                s * (0.28 + p),
                p,
                (e.id % 37) as f32,
                Vec3::new(0.48, 0.48, 0.42),
                0.35 * (1. - p),
            );
        }
        // At low FPS even one-tick shots retain a short, fading trace.
        let after = (elapsed - duration).max(0.);
        let alpha = 1. - after / 3.2;
        if alpha <= 0. {
            return;
        }
        let head = shot.at(elapsed);
        let pos = w22_protocol::math::pt((head.x * 1000.) as i64, (head.z * 1000.) as i64);
        if !self.cam.contains(pos, 18000) {
            return;
        }
        let tail = shot.at(elapsed.min(duration) - bore.trail * alpha);
        let width = (1.37 / self.ppm).max(0.038 * s);
        bar(self.g, tail, head, width, bore.color, alpha * 0.90, true);
        if after > 0. {
            return;
        }
        let t = shot.direction(elapsed);
        if self.invest(2) {
            bar(
                self.g,
                head - t * 0.25 * s,
                head + t * 0.065 * s,
                width * 1.72,
                WHITE,
                0.96,
                true,
            );
            if e.weapon == Some(Weapon::Aa) {
                let side = t.cross(Vec3::Y).normalize_or_zero() * 0.14;
                bar(
                    self.g,
                    tail + side,
                    head.lerp(tail, 0.59) + side,
                    width * 0.59,
                    bore.color,
                    0.72,
                    true,
                );
            }
        }
        halo(
            self.g,
            head,
            0.173 * s + width * 2.35,
            WHITE,
            if self.reduced { 0.41 } else { 0.83 },
        );
        if shot.arc > 0. && self.invest(15) {
            // A dark body and hot jacket keep the round legible against pale terrain.
            bar(
                self.g,
                head - t * 0.33 * s,
                head,
                width * 2.39,
                Vec3::new(0.44, 0.31, 0.16),
                0.94,
                false,
            );
            bar(
                self.g,
                head - t * 0.40 * s,
                head - t * 0.28 * s,
                width * 2.49,
                ORANGE,
                0.99,
                true,
            );
            // Trace the shell in curved segments. No straight chord cutting below the trajectory.
            let mut last = tail;
            for i in 1..=10 {
                let a = i as f32 / 10.;
                let dt = elapsed - bore.trail - 28. * a;
                if dt < 0. {
                    break;
                }
                let p = shot.at(dt);
                bar(
                    self.g,
                    p,
                    last,
                    width * (1. + a),
                    bore.color,
                    (1. - a) * 0.48,
                    true,
                );
                last = p;
                if i % 2 == 0 {
                    self.puff(
                        p,
                        width * (3.8 + 7. * a),
                        a,
                        i as f32,
                        Vec3::splat(0.54),
                        0.21 * (1. - a),
                    );
                }
            }
        }
    }

    fn impact(&mut self, e: &Effect, t: f32, at: Vec3, bore: Bore) {
        let artillery = e.weapon == Some(Weapon::Art);
        let burst = matches!(e.kind, EffectKind::Burst | EffectKind::Detonation);
        let dirt = e.kind == EffectKind::Miss || e.hit == 0;
        let s = match e.kind {
            EffectKind::Detonation => 1.15,
            EffectKind::Burst if artillery => 2.44,
            EffectKind::Burst => 2.84,
            EffectKind::Miss => 0.62,
            _ => bore.scale,
        };
        let duration = if burst { 57. } else { 29. + s * 6. };
        let age = t / duration;
        if age >= 1. || !self.cam.contains(e.at, 16500) {
            return;
        }
        let pulse = (1. - age * if burst { 2.9 } else { 3.85 }).max(0.);
        let at = at + Vec3::Y * (0.12 * s);
        let tone = if dirt && !burst {
            Vec3::new(0.67, 0.61, 0.48)
        } else {
            ORANGE
        };
        if pulse > 0. {
            halo(
                self.g,
                at,
                (0.57 + age * 3.4) * s,
                tone,
                pulse * (if self.reduced { 0.42 } else { 0.92 }),
            );
            if !self.reduced && (!dirt || burst) {
                halo(self.g, at, 0.72 * s, WHITE, pulse * pulse);
                self.light(at, pulse.powi(2) * s * 4.8);
            }
        }
        if !self.invest(3) {
            return;
        }
        let phase = (e.id % 73) as f32 * 0.649;
        if burst && age < 0.469 {
            let r = s * (0.38 + 5.8 * age.sqrt());
            let mut ground = self.cam.world(e.at, 100.);
            if at.y - ground.y < 4. || artillery {
                ground.y += 0.12;
                let circle = Mat4::from_translation(ground) * Mat4::from_scale(Vec3::new(r, 1., r));
                self.g.draw(
                    &Key::Plane,
                    circle,
                    Vec3::new(0.98, 0.78, 0.58),
                    4.39,
                    0.43 * (1. - age * 2.12),
                );
            }
        }
        if burst && !self.reduced && age < 0.42 && self.invest(8) {
            let heat = 1. - age / 0.42;
            for k in 0..4 {
                let theta = phase + k as f32 * 2.4;
                let drift = Vec3::new(theta.cos(), 1.42 + theta.sin() * 0.49, theta.sin());
                let core = at + drift * s * (0.12 + age * 1.72);
                let tint = Vec3::new(0.98, 0.13 + 0.65 * heat * heat, 0.047);
                self.puff(core, (0.32 + age * 0.86) * s, age, theta, tint, 0.93 * heat);
                halo(self.g, core, 0.56 * s, tint, heat * 0.84);
            }
        }
        let count = if self.detail == 2 {
            if burst { 22 } else { 13 }
        } else {
            6
        };
        if age < 0.78 && self.invest(count) {
            let seconds = t / (HZ as f32);
            for i in 0..count {
                let angle = phase + i as f32 * 2.39996;
                let life = (0.4 + 0.36 * angle.cos().abs()) * duration / HZ as f32;
                if seconds >= life {
                    continue;
                }
                let speed = (8.6 + angle.cos() * 4.1) * s.sqrt();
                let velocity =
                    Vec3::new(angle.sin(), 0.53 + 0.77 * (angle * 0.66).sin().abs(), angle.cos()) * speed;
                let track = |u: f32| at + velocity * u - Vec3::Y * (7.95 * u * u);
                let from = track((seconds - 0.041).max(0.));
                let to = track(seconds);
                let hot = (!dirt || burst) && (i % 4 != 0 || !burst);
                let color = if hot {
                    WHITE.lerp(ORANGE, seconds / life)
                } else {
                    Vec3::new(0.16, 0.14, 0.115)
                };
                let width = (if hot { 0.041 } else { 0.096 }) * s.sqrt();
                bar(
                    self.g,
                    from,
                    to,
                    width.max(1.48 / self.ppm),
                    color,
                    1. - seconds / life,
                    hot,
                );
                if hot && i % 3 == 0 {
                    halo(self.g, to, 0.14 * s, ORANGE, (1. - seconds / life) * 0.81);
                }
            }
        }
        let smoke = if dirt {
            Vec3::new(0.56, 0.49, 0.38)
        } else {
            Vec3::new(0.22, 0.24, 0.26)
        };
        for i in 0..if burst && self.detail > 1 { 5 } else { 2 } {
            if !self.invest(1) {
                break;
            }
            let angle = phase + i as f32 * 2.399;
            let drift = Vec3::new(
                angle.cos() * 0.78 + 0.28,
                0.9 + 0.51 * angle.cos(),
                angle.sin() * 0.78,
            );
            let center = at + drift * age * s * 2.82;
            let alpha = 0.73 * (1. - age) * (age * if burst { 3.2 } else { 7. }).min(1.);
            self.puff(center, s * (0.55 + age * 1.41), age, angle, smoke, alpha);
        }
    }
}

impl Barrage {
    pub(in crate::scene) fn draw(
        &mut self,
        g: &mut Gpu,
        cam: &Camera,
        v: &View,
        tick: f32,
        sources: &BTreeMap<(Id, usize), GunOrigin>,
        level: u8,
        reduced: bool,
    ) -> Vec4 {
        if self.side != v.side || self.seed != v.seed || v.tick < self.tick || v.tick - self.tick > 30 {
            self.starts.clear();
            self.landings.clear();
            self.seed.clone_from(&v.seed);
            self.side = v.side;
        }
        if self.tick != v.tick {
            self.landings.retain(|_, e| e.tick + 60 >= v.tick);
            self.starts.retain(|_, (end, ..)| *end >= v.tick - 18);
            self.tick = v.tick;
        }
        let detail = if cam.icons || reduced { 0 } else { level };
        let mut frame = Frame {
            g,
            cam,
            detail,
            reduced,
            ppm: (cam.scale * 1000.).max(1.),
            flash: Vec4::ZERO,
            budget: if detail == 2 { 500 } else { 156 },
        };
        for e in v.effects.iter().rev() {
            let elapsed = tick - e.tick as f32;
            if elapsed < 0. {
                continue;
            }
            let mut at = cam.world(e.at, 0.);
            if e.start_z != 0 {
                at.y = e.start_z as f32 * 0.001;
            }
            if e.kind == EffectKind::Shot {
                // Remember both endpoints. A change of visibility, LOD or gun
                // bearing during flight must not bend an already fired round.
                let artillery = e.weapon == Some(Weapon::Art);
                if elapsed > 45f32.max(e.flight as f32 + if artillery { 57. } else { 4. }) {
                    continue;
                }
                let &mut (_, origin, end) = self.starts.entry(e.id).or_insert_with(|| {
                    let p = sources
                        .get(&(e.source, e.station.max(1)))
                        .filter(|_| elapsed <= 5.)
                        .map_or(at, |x| x.muzzle);
                    (e.tick + e.flight.max(45), p, terminal(v, e))
                });
                let mut shot = Shot::new(origin, end, artillery, e.flight);
                if artillery {
                    // Simultaneous rounds from the pair of shoulders meet the
                    // same marked point at the same time along distinct arcs.
                    if e.station > 1 {
                        shot.arc *= if e.station.is_multiple_of(2) { 0.94 } else { 1.06 };
                    }
                    let due = e.tick + e.flight;
                    // Schedule dust on the first observation. A slow device
                    // may skip the entire last simulation window.
                    self.landings.entry(e.id).or_insert_with(|| Effect {
                        tick: due,
                        at: e.end,
                        kind: EffectKind::Burst,
                        start_z: (end.y * 1000.).round() as i64,
                        ..e.clone()
                    });
                }
                frame.launch(e, elapsed, shot, Bore::new(e.weapon));
            } else if elapsed < 57. {
                if e.kind == EffectKind::Detonation
                    && e.station > 1
                    && let Some(part) = sources.get(&(e.hit, e.station))
                {
                    at = part.bearing;
                }
                if e.kind != EffectKind::Detonation {
                    at.y += roof(v, e.hit);
                }
                let weapon = super::visible_caliber(v, e);
                frame.impact(e, elapsed, at, Bore::new(weapon));
            }
        }
        // The shot itself leaves the observation shortly after landing. Let
        // the dust settle even for a visible salvo that only hit bare ground.
        for impact in self.landings.values() {
            let elapsed = tick - impact.tick as f32;
            if elapsed < 0. {
                continue;
            }
            let at = Vec3::new(impact.at.x as f32, impact.start_z as f32, impact.at.y as f32) * 0.001;
            frame.impact(impact, elapsed, at, Bore::new(impact.weapon));
        }
        frame.flash
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projectile_meets_the_real_endpoint_on_the_due_tick() {
        let a = Vec3::new(1., 6., -7.);
        let b = Vec3::new(-83., 2., 25.);
        for (arc, flight) in [(true, 168), (false, 1), (false, 12)] {
            let s = Shot::new(a, b, arc, flight);
            assert_eq!(s.at(-2.), a);
            assert_eq!(s.at(flight as f32), b);
            assert_eq!(s.at(flight as f32 + 0.5), b);
            assert!(s.direction(0.).is_normalized());
            let mid = s.at(flight as f32 * 0.5);
            assert_eq!(mid.y > 4.1, arc);
        }
        assert!(Shot::new(a, a, false, 0).direction(0.).is_finite());
    }
}
