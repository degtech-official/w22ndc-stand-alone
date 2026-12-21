//! A short ring of paired imprints. It reads linked friendly vehicles only.
//! Distance and cassette spacing come from the same mounts as the moving belts.
use super::{camera::Camera, gpu::Gpu, mesh::Key, motion::Rigs};
use glam::{Mat4, Vec2, Vec3, Vec4};
use std::collections::{BTreeMap, VecDeque};
use w22_protocol::{
    math::{HZ, Id, Pos, pt},
    state::{Body, View},
};

const LIMIT: usize = 1024;
const LIFE: i64 = 19 * HZ;
struct Stamp {
    born: i64,
    a: Vec2,
    b: Vec2,
    width: f32,
}
#[derive(Default)]
pub(super) struct Prints {
    tick: Option<i64>,
    side: usize,
    seed: String,
    last: BTreeMap<Id, Body>,
    marks: VecDeque<Stamp>,
}
fn foot(b: Body, x: f32, z: f32) -> Vec2 {
    let (s, c) = (b.heading as f32 * std::f32::consts::PI / 18000.).sin_cos();
    Vec2::new(
        b.at.x as f32 * 0.001 + c * x - s * z,
        b.at.y as f32 * 0.001 + s * x + c * z,
    )
}
fn cell(at: Vec2) -> Pos {
    pt((at.x * 1000.).round() as i64, (at.y * 1000.).round() as i64)
}
impl Prints {
    pub fn sync(&mut self, v: &View, rigs: &mut Rigs) {
        if self.seed != v.seed || self.side != v.side || self.tick.is_some_and(|t| t > v.tick) {
            self.last.clear();
            self.marks.clear();
            self.tick = None;
            self.seed.clone_from(&v.seed);
            self.side = v.side;
        }
        if self.tick == Some(v.tick) {
            return;
        }
        if self.tick.is_some_and(|t| v.tick - t > HZ / 2) {
            self.last.clear();
        }
        self.tick = Some(v.tick);
        self.last
            .retain(|id, _| v.units.binary_search_by_key(id, |u| u.body.id).is_ok());
        let mut parts = Vec::new();
        for u in &v.units {
            let b = u.body;
            if !u.linked
                || b.air
                || b.lift > 120
                || b.riding != 0
                || b.hp <= 0
                || !u.parts.iter().any(|k| k.kind.tracks())
            {
                self.last.remove(&b.id);
                continue;
            }
            let old = self.last.entry(b.id).or_insert(b);
            let d = b.travel - old.travel;
            let turn = (b.turning - old.turning).abs();
            if d < 420 && turn < 2450 {
                continue;
            }
            let from = std::mem::replace(old, b);
            if d > 5000 || b.at.range2(from.at) > 5500 * 5500 || turn > 7200 {
                continue;
            }
            parts.clear();
            parts.extend(u.parts.iter().map(|k| k.kind));
            let Some(rig) = rigs.fit(&parts) else { continue };
            for sign in [-1., 1.] {
                // Only the last cassette on each side prints the ground.
                let Some(t) = rig
                    .stations
                    .iter()
                    .filter(|m| m.slot.starts_with("running-") && m.at[2] * sign > 0.)
                    .min_by(|a, b| a.at[0].total_cmp(&b.at[0]))
                else {
                    continue;
                };
                let dim = rigs.book.envelopes[&t.key];
                let x = t.at[0] - (dim[0] - dim[1]) * t.scale * 0.39;
                let a = foot(from, x, t.at[2]);
                let end = foot(b, x, t.at[2]);
                if a.distance_squared(end) < 0.004 {
                    continue;
                }
                if self.marks.len() == LIMIT {
                    self.marks.pop_front();
                }
                self.marks.push_back(Stamp {
                    born: v.tick,
                    a,
                    b: end,
                    width: dim[2] * t.scale,
                });
            }
        }
        while self.marks.front().is_some_and(|m| v.tick - m.born >= LIFE) {
            self.marks.pop_front();
        }
    }
    pub fn draw(&self, g: &mut Gpu, cam: &Camera, tick: f32) {
        let ppm = cam.scale * 1000.;
        if ppm < 6. {
            return;
        }
        for m in &self.marks {
            let age = (tick - m.born as f32) / LIFE as f32;
            if !(0.0..1.0).contains(&age) || m.width * ppm < 1.65 {
                continue;
            }
            let p = cell((m.a + m.b) * 0.5);
            if !cam.contains(p, 3200) {
                continue;
            }
            let a = cam.world(cell(m.a), 24.);
            let b = cam.world(cell(m.b), 24.);
            let edge = b - a;
            let across = Vec3::new(-edge.z, 0., edge.x).normalize_or_zero();
            if across == Vec3::ZERO {
                continue;
            }
            let pose = Mat4::from_cols(
                (edge * 0.524).extend(0.),
                Vec4::Y,
                (across * m.width * 0.533).extend(0.),
                ((a + b) * 0.5).extend(1.),
            );
            g.draw(
                &Key::Plane,
                pose,
                Vec3::ONE,
                3.25,
                0.337 * (1. - age) * (m.width * ppm * 0.2).min(1.),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_tread_uses_its_own_radius_in_a_pivot() {
        let mut b = Body::center(0);
        b.at = pt(0, 0);
        b.heading = 9000;
        assert!(foot(b, 0., 1.4).distance(Vec2::new(-1.4, 0.)) < 0.0001);
        assert!(foot(b, 0., -1.4).distance(Vec2::new(1.4, 0.)) < 0.0001);
    }
}
