use super::motion::Pose;
use std::f32::consts::PI;
use w22_protocol::{
    catalog::{Part, Weapon},
    math::{HZ, Id, delta, pt},
    state::{Body, TaskKind, Unit, View, Wait},
};

pub struct Actor {
    pub body: Body,
    pub parts: Vec<Part>,
    pub heading: f32,
    pub pose: Pose,
    pub speed: f32,
}
pub struct Sample {
    pub actors: Vec<Actor>,
    pub tick: f32,
}

const RAD: f32 = PI / 18000.;
fn ram(tick: f32, start: Option<i64>, ready: i64) -> (f32, f32) {
    let period = (5 * HZ - 1) as f32;
    if let Some(start) = start {
        let charge = ((tick - start as f32) / period).clamp(0., 1.);
        return (charge, ((charge - 0.978) * 45.46).clamp(0., 1.).powi(2));
    }
    let elapsed = tick - (ready - 24 * HZ) as f32;
    if ready > 0 && (-6.0..18.0).contains(&elapsed) {
        let stroke = if elapsed < 0. {
            ((elapsed + 6.6) / 6.6).powi(2)
        } else {
            (1. - elapsed / 18.).powi(2)
        };
        return ((1. - elapsed.max(0.) / 18.).sqrt(), stroke);
    }
    (0., 0.)
}
fn blend(a: i64, b: i64, f: f32) -> i64 {
    a + ((b - a) as f32 * f).round() as i64
}
fn angle(a: i64, b: i64, f: f32) -> i64 {
    (a + (delta(a, b) as f32 * f).round() as i64).rem_euclid(36000)
}
fn position(a: Body, b: Body, f: f32) -> Body {
    let trailer = b.trailer.map(|mut next| {
        if let Some(old) = a.trailer.filter(|t| t.kind == next.kind) {
            next.at = pt(blend(old.at.x, next.at.x, f), blend(old.at.y, next.at.y, f));
            next.heading = angle(old.heading, next.heading, f);
        }
        next
    });
    Body {
        trailer,
        at: pt(blend(a.at.x, b.at.x, f), blend(a.at.y, b.at.y, f)),
        lift: blend(a.lift, b.lift, f),
        heading: angle(a.heading, b.heading, f),
        aim: angle(a.aim, b.aim, f),
        travel: blend(a.travel, b.travel, f),
        turning: blend(a.turning, b.turning, f),
        ..b
    }
}
impl Sample {
    pub fn new(v: &View, before: Option<&View>, since: f32, rate: f32) -> Self {
        let old =
            before.filter(|a| a.seed == v.seed && a.side == v.side && (1..=15).contains(&(v.tick - a.tick)));
        let gap = old.map_or(0, |a| v.tick - a.tick);
        let f = (since * rate * HZ as f32 / gap.max(1) as f32).clamp(0., 1.);
        let tick = v.tick as f32 - gap as f32 * (1. - f);
        let mut actors = Vec::with_capacity(v.units.len() + v.contacts.len());
        let mut add = |current: Body, prev: Option<Body>, u: Option<&Unit>, parts: Vec<Part>| {
            if current.hull.is_none() || current.hp <= 0 {
                return;
            }
            let prior = prev.unwrap_or(current);
            let b = position(prior, current, f);
            let travel = current.travel - prior.travel;
            let peak = u.map_or(520., |u| (u.speed * gap / HZ).max(1) as f32);
            let speed = (travel as f32 / peak).clamp(0., 1.);
            let handling = u.is_some_and(|u| {
                u.queue.iter().any(|t| {
                    t.running
                        && t.wait == Wait::None
                        && matches!(
                            t.kind,
                            TaskKind::Load
                                | TaskKind::Unload
                                | TaskKind::Inspect
                                | TaskKind::Stock
                                | TaskKind::Repair
                                | TaskKind::Supply
                                | TaskKind::Handoff
                                | TaskKind::Refit
                                | TaskKind::PassRaw
                                | TaskKind::LoadId
                                | TaskKind::LoadRaw
                                | TaskKind::UnloadRaw
                                | TaskKind::Service
                                | TaskKind::SwapCpu
                                | TaskKind::BoardSwap
                        )
                })
            });
            let elapsed = tick - b.shot_tick as f32;
            let kick = if b.shot_tick >= 0 && elapsed >= 0. {
                (1. - elapsed / 8.).max(0.).powi(2)
            } else {
                0.
            };
            let target = u
                .and_then(|u| v.contact(u.target))
                .filter(|c| c.visible)
                .map(|c| c.body);
            let mut pitch = target.map_or(0., |t| {
                ((t.lift + t.height / 2 - b.lift - b.height) as f32).atan2(b.at.dist(t.at) as f32)
            });
            if b.weapon == Some(Weapon::Art)
                && (target.is_some()
                    || (0.0..=17.).contains(&elapsed) && b.shot_tick >= 0
                    || u.is_some_and(|u| u.queue.iter().any(|t| t.kind == TaskKind::Salvo && t.running)))
            {
                pitch = (pitch.tan() + 1.04).atan();
            }
            let (charge, stroke) = u.map_or((0., 0.), |u| {
                let task = u
                    .queue
                    .iter()
                    .find(|t| t.kind == TaskKind::Pulse && t.running && t.started >= 0);
                ram(tick, task.map(|t| t.started), u.systems.next_pulse)
            });
            let pose = Pose {
                turn: delta(b.heading, b.aim) as f32 * RAD,
                pitch,
                kick,
                travel: b.travel as f32 * 0.001,
                turning: b.turning as f32 * RAD,
                time: tick / HZ as f32 + (b.id % 19) as f32 * 0.513,
                scan: u.is_some_and(|u| u.scan_until > v.tick),
                handling,
                building: None,
                fold: if handling { 0. } else { 0.61 + speed * 0.39 },
                thrust: if b.air { 0.50 + speed * 0.38 } else { 0. },
                disabled: u.is_some_and(|u| u.energy == 0),
                charge,
                stroke,
                armed: u.is_some_and(|u| u.systems.armed),
            };
            actors.push(Actor {
                body: b,
                parts,
                heading: b.heading as f32 * RAD,
                pose,
                speed,
            });
        };
        for u in &v.units {
            let last = old.and_then(|v| v.unit(u.body.id)).map(|a| a.body);
            add(u.body, last, Some(u), u.parts.iter().map(|i| i.kind).collect())
        }
        // Never blend towards an unobserved point, even when a sighting is recent.
        for c in v.contacts.iter().filter(|c| c.visible) {
            let last = old
                .and_then(|v| v.contact(c.body.id))
                .filter(|a| a.visible)
                .map(|a| a.body);
            add(c.body, last, None, c.modules.clone());
        }
        Self { actors, tick }
    }
    pub fn actor(&self, id: Id) -> Option<&Actor> {
        self.actors.iter().find(|a| a.body.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_piston_hits_at_the_logical_pulse_and_retracts() {
        let start = 51;
        let ready = start + 5 * HZ - 1 + 24 * HZ;
        assert_eq!(ram(305., Some(start), 0).1, 0.);
        assert!(ram(348., Some(start), 0).1 < ram(349., None, ready).1);
        assert_eq!(ram(350., None, ready).1, 1.);
        assert_eq!(ram(368., None, ready).1, 0.);
        assert_eq!(ram(369., None, 0), (0., 0.));
    }
    #[test]
    fn interpolation_takes_the_short_arc() {
        assert_eq!(angle(35000, 1000, 0.5), 0);
        assert_eq!(angle(350, 35550, 0.5), 35950);
    }
}
