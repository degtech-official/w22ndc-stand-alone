use super::motion::{GUNS, GunPose, Pose};
use std::f32::consts::PI;
use w22_protocol::{
    armament::Orientation,
    catalog::{Part, Weapon},
    math::{HZ, Id, delta, pt},
    state::{Body, Contact, TaskKind, Trailer, Unit, View, Wait},
};

#[derive(Clone, Copy)]
enum Source<'a> {
    Own(&'a Unit),
    Seen(&'a Contact),
}

impl<'a> Source<'a> {
    fn body(self) -> Body {
        match self {
            Self::Own(u) => u.body,
            Self::Seen(c) => c.body,
        }
    }
    fn arm(self, index: usize) -> Option<Orientation> {
        match self {
            Self::Own(u) => u.station(index + 1).map(|a| a.orientation()),
            Self::Seen(c) if index == 0 => {
                let b = c.body;
                let weapon = b.weapon?;
                let attached = c.modules.iter().filter(|k| k.gun().is_some()).count()
                    > c.secondary.iter().filter(|a| a.attached).count();
                Some(Orientation {
                    weapon,
                    attached,
                    aim: b.aim,
                    shot_tick: b.shot_tick,
                })
            }
            Self::Seen(c) => c.secondary.get(index - 1).copied(),
        }
    }
    fn unit(self) -> Option<&'a Unit> {
        match self {
            Self::Own(unit) => Some(unit),
            Self::Seen(_) => None,
        }
    }
}

pub struct Actor<'a> {
    pub body: Body,
    source: Source<'a>,
    pub heading: f32,
    pub pose: Pose,
    pub speed: f32,
}
impl<'a> Actor<'a> {
    pub fn unit(&self) -> Option<&'a Unit> {
        self.source.unit()
    }
    // Resolve only the assemblies actually visible in the viewport.
    pub(super) fn parts<'b>(&'b self, scratch: &'b mut Vec<Part>) -> &'b [Part] {
        let incomplete = self.pose.guns.iter().any(|g| g.detached);
        scratch.clear();
        match self.source {
            Source::Seen(c) if !incomplete => return &c.modules,
            Source::Seen(c) => scratch.extend_from_slice(&c.modules),
            Source::Own(u) => scratch.extend(u.parts.iter().map(|p| p.kind)),
        }
        // Reserve the empty bearing in the drawing only. An absent primary
        // must never move a remaining magazine or barrel into its position.
        if incomplete {
            for i in 0..GUNS {
                if self.pose.guns[i].detached
                    && let Some(a) = self.source.arm(i)
                {
                    let before = scratch
                        .iter()
                        .enumerate()
                        .filter(|(_, k)| k.gun().is_some())
                        .nth(i)
                        .map_or(scratch.len(), |(j, _)| j);
                    scratch.insert(before, a.weapon.module());
                }
            }
        }
        scratch
    }
}

pub struct Sample<'a> {
    pub actors: Vec<Actor<'a>>,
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
pub(super) fn trailer(before: Option<Trailer>, mut next: Trailer, f: f32) -> Trailer {
    if let Some(old) = before.filter(|t| t.kind == next.kind) {
        next.at = pt(blend(old.at.x, next.at.x, f), blend(old.at.y, next.at.y, f));
        next.heading = angle(old.heading, next.heading, f);
    }
    next
}
fn position(a: Body, b: Body, f: f32) -> Body {
    let trailer = b.trailer.map(|next| trailer(a.trailer, next, f));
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
// The view can have gaps and can change order when machines leave. For a
// large view reuse a single index for all queries within this snapshot.
pub(crate) fn positions<'a, T>(
    rows: &'a [T],
    key: impl Fn(&T) -> Id + 'a,
) -> impl Fn(Id) -> Option<usize> + 'a {
    let index = (rows.len() > 16).then(|| {
        let mut keys: Vec<_> = rows.iter().enumerate().map(|(i, row)| (key(row), i)).collect();
        keys.sort_unstable();
        keys
    });
    move |id| {
        if let Some(keys) = &index {
            let at = keys.partition_point(|&(n, _)| n < id);
            let &(n, i) = keys.get(at)?;
            (n == id).then_some(i)
        } else {
            rows.iter().position(|r| key(r) == id)
        }
    }
}

pub(crate) fn by_id<'a, T>(rows: &'a [T], key: impl Fn(&T) -> Id + 'a) -> impl Fn(Id) -> Option<&'a T> + 'a {
    let find = positions(rows, key);
    move |id| find(id).map(|i| &rows[i])
}
#[path = "pacing.rs"]
mod pacing;

fn neighboring(a: &View, b: &View) -> bool {
    a.seed == b.seed && a.side == b.side && (1..=15).contains(&(b.tick - a.tick))
}

#[derive(Default)]
pub(crate) struct Timeline {
    segment: Option<pacing::Segment>,
    earlier: Vec<Body>,
}

impl Timeline {
    pub(crate) fn observe(
        &mut self,
        earlier: Option<&View>,
        previous: Option<&View>,
        current: &View,
        arrived: std::time::Instant,
        rate: u8,
        fps: u16,
    ) {
        self.earlier.clear();
        let Some(prev) = previous.filter(|a| neighboring(a, current)) else {
            self.segment = None;
            return;
        };
        let gap = current.tick - prev.tick;
        let period = std::time::Duration::from_secs_f64(gap as f64 / (HZ * i64::from(rate.max(1))) as f64);
        let older = earlier.filter(|v| neighboring(v, prev) && prev.tick - v.tick == gap);
        let last = older.and(self.segment);
        let step = pacing::Segment::next(last, arrived, period, fps);
        if step.needs_previous()
            && let Some(view) = older
        {
            // Only poses are needed for the unfinished part of the last turn.
            // Avoid keeping a third terrain, unit inventory and command queues.
            self.earlier.extend(view.units.iter().map(|u| u.body));
            self.earlier
                .extend(view.contacts.iter().filter(|c| c.visible).map(|c| c.body));
        }
        self.segment = Some(step);
    }

    pub(crate) fn sample<'v>(
        &self,
        current: &'v View,
        previous: Option<&View>,
        now: std::time::Instant,
    ) -> Sample<'v> {
        let f = self.segment.map_or(1., |s| s.fraction(now));
        let old = previous.filter(|a| neighboring(a, current));
        Sample::between(current, old, f, if f < 0. { &self.earlier } else { &[] })
    }
}

fn displayed(earlier: Option<Body>, previous: Option<Body>, current: Body, f: f32) -> Body {
    let Some(prior) = previous else {
        return current;
    };
    if f >= 0. {
        return position(prior, current, f);
    }
    let start = earlier
        .filter(|a| a.side == prior.side && a.hull == prior.hull)
        .unwrap_or(prior);
    let at = position(start, prior, 1. + f);
    // Keep health, latest shot tick, attached cargo and all other non-spatial
    // values current, including when a tow has just been released.
    position(at, current, 0.)
}

impl<'a> Sample<'a> {
    #[cfg(test)]
    pub fn new(v: &'a View, before: Option<&View>, since: f32, rate: f32) -> Self {
        let old = before.filter(|a| neighboring(a, v));
        let gap = old.map_or(0, |a| v.tick - a.tick);
        let f = (since * rate * HZ as f32 / gap.max(1) as f32).clamp(0., 1.);
        Self::between(v, old, f, &[])
    }
    fn between(v: &'a View, old: Option<&View>, f: f32, earlier: &[Body]) -> Self {
        let gap = old.map_or(0, |a| v.tick - a.tick);
        let tick = v.tick as f32 - gap as f32 * (1. - f);
        let lead = by_id(earlier, |b| b.id);
        let mut actors = Vec::with_capacity(v.units.len() + v.contacts.len());
        let current_contacts = by_id(&v.contacts, |c| c.body.id);
        let mut add = |prev: Option<Source<'_>>, source: Source<'a>| {
            let current = source.body();
            let u = source.unit();
            if current.hull.is_none() || current.hp <= 0 {
                return;
            }
            let prior = prev.map_or(current, Source::body);
            let b = displayed(lead(current.id).copied(), prev.map(Source::body), current, f);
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
            let mut guns = [GunPose::default(); GUNS];
            for (index, pose) in guns.iter_mut().enumerate() {
                let Some(now) = source.arm(index) else { break };
                let weapon = now.weapon;
                let aim = if index == 0 {
                    b.aim
                } else {
                    prev.and_then(|s| s.arm(index))
                        .filter(|a| a.weapon == weapon && a.attached == now.attached)
                        .map_or(now.aim, |then| angle(then.aim, now.aim, f.max(0.)))
                };
                let elapsed = tick - now.shot_tick as f32;
                let kick = if now.shot_tick >= 0 && elapsed >= 0. {
                    (1. - elapsed / if weapon == Weapon::Art { 18. } else { 8. })
                        .max(0.)
                        .powi(2)
                } else {
                    0.
                };
                let target = u
                    .and_then(|unit| unit.station(index + 1))
                    .and_then(|a| current_contacts(a.target))
                    .filter(|c| c.visible)
                    .map(|c| c.body);
                let mut pitch = target.map_or(0., |t| {
                    ((t.lift + t.height / 2 - b.lift - b.height) as f32).atan2(b.at.dist(t.at) as f32)
                });
                if weapon == Weapon::Art
                    && (target.is_some()
                        || (0.0..=17.).contains(&elapsed) && now.shot_tick >= 0
                        || u.is_some_and(|u| {
                            u.queue
                                .iter()
                                .any(|t| t.kind == TaskKind::Salvo && t.station == index + 1 && t.running)
                        }))
                {
                    pitch = (pitch.tan() + 1.04).atan();
                }
                *pose = GunPose {
                    turn: delta(b.heading, aim) as f32 * RAD,
                    pitch,
                    kick,
                    detached: !now.attached,
                };
            }
            let (charge, stroke) = u.map_or((0., 0.), |u| {
                let task = u
                    .queue
                    .iter()
                    .find(|t| t.kind == TaskKind::Pulse && t.running && t.started >= 0);
                ram(tick, task.map(|t| t.started), u.systems.next_pulse)
            });
            let pose = Pose {
                guns,
                travel: b.travel as f32 * 0.001,
                turning: b.turning as f32 * RAD,
                time: tick / HZ as f32 + (b.id % 19) as f32 * 0.513,
                scan: u.is_some_and(|u| u.scan_until > v.tick),
                handling,
                building: None,
                grips: [None; 2],
                fold: if handling { 0. } else { 0.61 + speed * 0.39 },
                thrust: if b.air { 0.50 + speed * 0.38 } else { 0. },
                disabled: u.is_some_and(|u| u.energy == 0),
                charge,
                stroke,
                armed: u.is_some_and(|u| u.systems.armed),
            };
            actors.push(Actor {
                body: b,
                source,
                heading: b.heading as f32 * RAD,
                pose,
                speed,
            });
        };
        let units = by_id(old.map_or(&[][..], |a| &a.units), |u| u.body.id);
        for u in &v.units {
            add(units(u.body.id).map(Source::Own), Source::Own(u));
        }
        // Never blend towards an unobserved point, even when a sighting is recent.
        let contacts = by_id(old.map_or(&[][..], |a| &a.contacts), |c| c.body.id);
        for c in v.contacts.iter().filter(|c| c.visible) {
            let last = contacts(c.body.id).filter(|a| a.visible).map(Source::Seen);
            add(last, Source::Seen(c));
        }
        Self { actors, tick }
    }
    pub fn actor(&self, id: Id) -> Option<&Actor<'a>> {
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
    fn sample_index_matches_direct_read_on_small_and_large_out_of_order_views() {
        for n in [0, 1, 16, 17, 51, 246] {
            let entries: Vec<_> = (0..n)
                .rev()
                .map(|i| ((i * 73) % 503, i))
                .chain([(77, 1), (77, 2)])
                .collect();
            let lookup = by_id(&entries, |&(id, _)| id);
            for id in -1..504 {
                assert_eq!(lookup(id), entries.iter().find(|e| e.0 == id));
            }
        }
    }
    #[test]
    fn early_pose_turns_on_the_observed_path_without_restoring_old_visibility_or_cargo() {
        let start = Body {
            at: pt(0, 0),
            heading: 35900,
            aim: 100,
            travel: 0,
            trailer: Some(Trailer {
                kind: Part::HullS,
                at: pt(-3200, 0),
                heading: 35900,
            }),
            ..Body::center(0)
        };
        let turn = Body {
            at: pt(120, 0),
            heading: 100,
            aim: 35900,
            travel: 120,
            ..start
        };
        let latest = Body {
            at: pt(120, 100),
            hp: 80,
            shot_tick: 62,
            trailer: None,
            travel: 220,
            ..turn
        };
        let pose = displayed(Some(start), Some(turn), latest, -0.5);
        assert_eq!(
            (pose.at, pose.heading, pose.aim, pose.travel),
            (pt(60, 0), 0, 0, 60)
        );
        assert_eq!((pose.hp, pose.shot_tick, pose.trailer), (80, 62, None));
        assert_eq!(displayed(Some(start), Some(turn), latest, 0.5).at, pt(120, 50));
        assert_eq!(displayed(Some(start), None, latest, -0.5).at, latest.at);
        assert_eq!(displayed(None, Some(turn), latest, -0.5).at, turn.at);
    }
    #[test]
    fn interpolation_takes_the_short_arc() {
        assert_eq!(angle(35000, 1000, 0.5), 0);
        assert_eq!(angle(350, 35550, 0.5), 35950);
    }
}
