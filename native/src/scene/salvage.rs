//! Client-side animation of an observed transfer. The filtered view is
//! authoritative: an approach can close the fingers, never take the item.
use super::{
    gpu::Gpu,
    layout::{Catalog, Hold, Mount},
    mesh::Key,
};
use glam::{Mat4, Vec2, Vec3};
use std::collections::BTreeMap;
use std::f32::consts::{FRAC_PI_2, TAU};
use w22_protocol::{
    catalog::Part,
    math::{BATCH, Id},
    state::{TaskKind, Unit, View, Wait},
};

#[derive(Default)]
pub(super) struct Salvage {
    last: Option<(usize, i64)>,
    seed: String,
    jobs: BTreeMap<Id, [Option<Transfer>; 2]>,
    decks: BTreeMap<Id, Deployment>,
    pub trolleys: super::trolley::Trolleys,
    pub depot: super::depot::Depot,
    stock: BTreeMap<Id, Level>,
}

#[derive(Clone, Copy)]
struct Deployment {
    from: f32,
    start: i64,
    raised: bool,
    span: f32,
}
impl Deployment {
    fn initial(raised: bool) -> Self {
        Self {
            from: u8::from(raised) as f32,
            raised,
            start: 0,
            span: 1.,
        }
    }
    fn sample(self, at: f32, reduced: bool) -> f32 {
        let target = u8::from(self.raised) as f32;
        if reduced || self.from == target {
            return target;
        }
        self.from + (target - self.from) * ((at - self.start as f32) / self.span).clamp(0., 1.)
    }
    fn set(&mut self, raised: bool, start: i64, duration: f32) {
        if raised == self.raised {
            return;
        }
        self.from = self.sample(start as f32, false);
        self.start = start;
        self.raised = raised;
        self.span = duration * (self.from - u8::from(raised) as f32).abs().max(0.125);
    }
}
pub(crate) fn has_load(u: &Unit) -> bool {
    u.systems.metal > 0 || u.systems.electronics > 0 || u.cargo.iter().any(|e| !e.tow)
}

#[derive(Clone, Copy)]
struct Level {
    most: usize,
    left: usize,
    previous: f32,
    changed: i64,
}
impl Level {
    fn height(self, tick: f32) -> f32 {
        let amount = self.left as f32 / self.most as f32;
        let target = 0.32 + 0.68 * amount.sqrt();
        let k = ease(tick - self.changed as f32, 0., 15.);
        self.previous + (target - self.previous) * k
    }
    fn count(&mut self, now: i64, left: usize) {
        if self.left != left {
            self.previous = self.height(now as f32);
            self.most = self.most.max(left);
            self.left = left;
            self.changed = now;
        }
    }
}

#[derive(Clone, Copy)]
struct Transfer {
    item: Id,
    lane: usize,
    kind: Part,
    begin: i64,
    due: i64,
    received: Option<i64>,
}
impl Transfer {
    fn confirm(&mut self, tick: i64, previous: i64) {
        self.received.get_or_insert(self.due.clamp(previous, tick));
    }
    fn tempo(self) -> f32 {
        (48. / (self.received.unwrap_or(self.due) - self.begin).max(1) as f32).clamp(1., 2.7)
    }
    fn sample(self, tick: f32) -> Grip {
        let end = self.received.unwrap_or(self.due) as f32;
        let tempo = self.tempo();
        let elapsed = self.received.map_or(0., |t| (tick - t as f32).max(0.)) * tempo;
        let duration = (end - self.begin as f32).clamp(1., 48.);
        let progress = 1. - ((end - tick) / duration).clamp(0., 1.);
        Grip {
            item: self.item,
            lane: self.lane,
            kind: self.kind,
            reach: ease(progress, 0., 0.66) * (1. - ease(elapsed, 73., 86.)),
            close: ease(progress, 0.64, 0.94) * (1. - ease(elapsed, 43., 50.)),
            elapsed,
        }
    }
}

fn enabled(unit: &Unit) -> [bool; 2] {
    let mut arms = [false; 2];
    for (arm, part) in arms
        .iter_mut()
        .zip(unit.parts.iter().filter(|p| p.kind == Part::Manipulator))
    {
        *arm = part.condition > 0;
    }
    arms
}
fn working(unit: &Unit) -> Option<&w22_protocol::state::Task> {
    unit.queue
        .iter()
        .find(|t| t.kind == TaskKind::Load && t.running && t.wait == Wait::None && t.pick != 0)
}

impl Salvage {
    pub fn sync(&mut self, view: &View) {
        let tick = view.tick;
        let previous = self.last.filter(|(side, before)| {
            *side == view.side && view.seed == self.seed && (0..=BATCH * 3).contains(&(tick - before))
        });
        if previous.is_some_and(|(_, prev)| prev == tick) {
            return;
        }
        if previous.is_none() {
            self.jobs.clear();
            self.stock.clear();
            self.decks.clear();
            self.trolleys.reset();
            self.depot.reset();
            self.seed.clone_from(&view.seed);
        }
        let prev = previous.map_or(tick, |(_, n)| n);
        self.last = Some((view.side, tick));
        for pile in &view.piles {
            if tick - pile.seen >= BATCH {
                continue;
            }
            if pile.empty {
                self.stock.remove(&pile.id);
            } else if !pile.more && !pile.items.is_empty() {
                let left = pile.items.len();
                self.stock
                    .entry(pile.id)
                    .or_insert(Level {
                        most: left,
                        left,
                        previous: 1.,
                        changed: tick,
                    })
                    .count(tick, left);
            }
        }
        let units = super::frame::by_id(&view.units, |u| u.body.id);
        self.jobs.retain(|id, slots| {
            let Some(u) =
                units(*id).filter(|u| u.linked && u.energy > 0 && u.body.side == view.side && u.body.hp > 0)
            else {
                return false;
            };
            let arms = enabled(u);
            let work = working(u);
            for (slot, active) in slots.iter_mut().zip(arms) {
                let Some(t) = slot else { continue };
                if !active {
                    *slot = None;
                } else if u.cargo.iter().any(|c| c.id == t.item) {
                    t.confirm(tick, prev);
                    if t.received.is_some_and(|n| tick - n > 86 + BATCH) {
                        *slot = None
                    }
                } else if let Some(task) = work.filter(|w| w.pick == t.item) {
                    t.due = tick + task.left.max(0);
                } else {
                    *slot = None;
                }
            }
            slots.iter().any(Option::is_some)
        });
        // A newly visible hostile unit appears as observed. Do not invent
        // a loading sequence for an operation hidden by fog of war.
        for contact in view.contacts.iter().filter(|c| c.visible) {
            self.trolleys.observe(contact.body, &contact.wagons, tick, None);
        }
        for u in &view.units {
            let since = u
                .train()
                .last()
                .filter(|_| u.linked && self.decks.contains_key(&u.body.id))
                .map(|t| {
                    self.jobs
                        .get(&u.body.id)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .find(|g| g.kind == t.kind && u.cargo.iter().any(|e| e.id == g.item && e.tow))
                        .and_then(|g| g.received)
                        .filter(|at| *at >= prev)
                        .unwrap_or(tick)
                });
            self.trolleys.observe(u.body, &u.wagons, tick, since);
        }
        self.depot.sync(view, prev, &self.trolleys, &units);
        self.trolleys.finish(tick);
        self.decks.retain(|id, _| {
            units(*id).is_some_and(|u| u.linked && u.body.side == view.side && u.body.hp > 0)
        });
        for u in &view.units {
            if !u.linked || u.body.side != view.side || u.body.hp <= 0 {
                continue;
            }
            let active = has_load(u);
            let deck = self
                .decks
                .entry(u.body.id)
                .or_insert_with(|| Deployment::initial(active));
            if deck.raised != active {
                let grab = self
                    .jobs
                    .get(&u.body.id)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .find(|t| !t.kind.spec().tow && t.received.is_some_and(|step| step >= prev));
                let off = (!active)
                    .then(|| {
                        view.log
                            .iter()
                            .rev()
                            .take_while(|e| e.tick > prev)
                            .find(|e| {
                                e.object == u.body.id && matches!(e.code.as_str(), "DELIVERED" | "UNLOADED")
                            })
                            .map(|e| e.tick)
                    })
                    .flatten();
                let at = off.or_else(|| grab.and_then(|t| t.received)).unwrap_or(tick);
                let tempo = if off.is_some() {
                    2.
                } else {
                    grab.map_or(1., |t| t.tempo())
                };
                deck.set(active, at, 27. / tempo);
            }
            if u.energy == 0 {
                continue;
            }
            let Some(task) = working(u) else { continue };
            if task.left <= 0 || u.cargo.iter().any(|e| e.id == task.pick) {
                continue;
            }
            let Some(pile) = view
                .piles
                .iter()
                .find(|p| p.id == task.target && tick - p.seen < BATCH && !p.empty)
            else {
                continue;
            };
            // A part is only shown at the front of a machine actually approaching this lip.
            let toward = w22_protocol::math::bearing(pile.at.x - u.body.at.x, pile.at.y - u.body.at.y);
            if w22_protocol::math::delta(u.body.heading, toward).abs() > 2300
                || u.body.at.dist(pile.at) > 7400
                || u.body.lift > 480
            {
                continue;
            }
            let Some(item) = pile.top.iter().chain(&pile.items).find(|e| e.id == task.pick) else {
                continue;
            };
            let arms = enabled(u);
            if !arms.contains(&true) {
                continue;
            }
            let slots = self.jobs.entry(u.body.id).or_default();
            if slots.iter().flatten().any(|g| g.item == task.pick) {
                continue;
            }
            let first = u.cargo.len() % 2;
            let Some(i) = [first, 1 - first]
                .into_iter()
                .find(|&i| arms[i] && slots[i].is_none_or(|t| t.sample(tick as f32).elapsed >= 79.))
            else {
                continue;
            };
            slots[i] = Some(Transfer {
                item: item.id,
                lane: first,
                kind: item.kind,
                begin: prev,
                due: tick + task.left,
                received: None,
            });
        }
    }
    pub fn deployment(&self, id: Id, at: f32, reduced: bool) -> f32 {
        self.decks.get(&id).map_or(0., |deck| deck.sample(at, reduced))
    }
    pub fn grips(&self, id: Id, at: f32) -> [Option<Grip>; 2] {
        self.jobs
            .get(&id)
            .map_or([None; 2], |slots| slots.map(|slot| slot.map(|t| t.sample(at))))
    }
    pub fn height(&self, id: Id, at: f32) -> f32 {
        self.stock.get(&id).map_or(1., |level| level.height(at))
    }
}
fn ease(t: f32, a: f32, b: f32) -> f32 {
    let x = ((t - a) / (b - a)).clamp(0., 1.);
    x * x * (3. - 2. * x)
}

// Three joint centres and the palm match the authored manipulator in
// all LODs. Distances are local to the mount, never engine coordinates.
const SOCKET: Vec3 = Vec3::new(-1.26256, 0.2287, 0.);
const LENGTH: [f32; 3] = [0.968294, 0.902671, 0.678735];
const HOME: [f32; 4] = [0.681495, -0.255246, -0.471099, -0.173];
const PALM: f32 = 0.472 + 0.051 / 0.858;
const START: Vec3 = Vec3::new(2.015, -0.926, 0.);
const LUG: Vec3 = Vec3::new(0.19, 0.044, 0.152);

#[derive(Clone, Copy)]
pub(super) struct Grip {
    pub item: Id,
    lane: usize,
    kind: Part,
    reach: f32,
    close: f32,
    pub elapsed: f32,
}
pub(super) struct Arm {
    rot: [f32; 4],
    yaw: f32,
    roll: f32,
    close: f32,
    socket: Mat4,
}

fn solve(at: Vec3, pitch: f32, last: f32) -> [f32; 4] {
    // Solve two links after subtracting the specified wrist and elbow.
    let wrist = pitch - FRAC_PI_2;
    let [a, b, c] = LENGTH;
    let p = Vec2::new(at.x.hypot(at.z), at.y) - Vec2::from_angle(wrist) * PALM - Vec2::from_angle(last) * c;
    let d = p.length().clamp((a - b).abs() + 1e-4, a + b - 1e-4);
    let pivot = p.y.atan2(p.x);
    let cosine = |x: f32, y: f32| ((x * x + d * d - y * y) / (2. * x * d)).clamp(-1., 1.).acos();
    let absolute = [pivot + cosine(a, b), pivot - cosine(b, a), last, wrist];
    let mut previous = 0.;
    std::array::from_fn(|i| {
        let v = absolute[i] - HOME[i];
        let angle = v - previous;
        previous = v;
        angle
    })
}

impl Arm {
    fn new(g: Grip, side: f32, bottom: f32, dock: Option<Vec3>) -> Self {
        // Swing around the outside of each track. Crossing the centre line
        // before clearing the hull would pass through the other shoulder.
        let t = g.elapsed;
        let lift = ease(t, 0., 13.);
        let extend = ease(t, 25., 36.) - ease(t, 58., 68.);
        let lower = ease(t, 33., 43.) - ease(t, 50., 60.);
        let high = lift - lower;
        let turn = ease(t, 8., 34.) - ease(t, 59., 79.);
        let (end, angle, twist) = if let Some(at) = dock {
            let angle = -side * (side * at.z).atan2(at.x).rem_euclid(TAU);
            let turn_back = if side > 0. { TAU } else { 0. };
            (at, angle, FRAC_PI_2 - angle - turn_back)
        } else {
            (Vec3::new(1.09, -0.15 + bottom / 0.858, 0.), side * 0.95, 0.)
        };
        let yaw = angle * turn;
        let roll = twist * turn;
        let pitch = -0.11 * high * (1. - turn);
        let last = -0.805 * (1. - lift) + (-0.095 + 0.55 * extend) * high - 0.44 * lower;
        let radius = START.x * (1. - lift) + 1.33 * (lift - extend) + end.x.hypot(end.z) * extend;
        let vertical = START.y * (1. - lift) + (0.26 + 0.38 * bottom) * high + end.y * lower;
        let point = Vec3::new(radius * yaw.cos(), vertical, -radius * yaw.sin());
        let angles = solve(point, pitch, last);
        let folded = [0.26 * 0.61, -0.66 * 0.61, 0.21 * 0.61, 0.19 * 0.61];
        Self {
            rot: std::array::from_fn(|i| folded[i] + (angles[i] - folded[i]) * g.reach),
            yaw: yaw * g.reach,
            roll: roll * g.reach,
            close: g.close,
            socket: Mat4::from_translation(point)
                * Mat4::from_rotation_y(yaw)
                * Mat4::from_rotation_z(pitch)
                * Mat4::from_rotation_y(roll),
        }
    }
    pub fn joint(&self, name: &str) -> Mat4 {
        match name {
            "Link 1" => Mat4::from_rotation_y(self.yaw) * Mat4::from_rotation_z(self.rot[0]),
            "Link 2" => Mat4::from_rotation_z(self.rot[1]),
            "Link 3" => Mat4::from_rotation_z(self.rot[2]),
            "Wrist" => {
                Mat4::from_rotation_z(self.rot[3])
                    * Mat4::from_axis_angle(Vec2::from_angle(HOME[3]).extend(0.), -self.roll)
            }
            _ => self.finger(name.as_bytes()),
        }
    }
    fn finger(&self, node: &[u8]) -> Mat4 {
        let [
            b'F',
            b'i',
            b'n',
            b'g',
            b'e',
            b'r',
            b' ',
            j @ b'1'..=b'3',
            b'.',
            i @ b'1'..=b'3',
        ] = node
        else {
            return Mat4::IDENTITY;
        };
        // The middle finger meets the long edge. The two other tips meet
        // opposite corners, independently of the direction of the wrist.
        let angle = (j - b'1') as f32 * TAU / 3.;
        let axis = Vec3::new(
            HOME[3].sin() * angle.sin(),
            -HOME[3].cos() * angle.sin(),
            angle.cos(),
        );
        let a = if *j == b'1' { 0.5921842 } else { 0.62189345 };
        let flex = match i {
            b'1' => a - 0.893,
            b'2' => 0.014 - 0.189 - (a - 0.893),
            _ => 0.308 - (0.014 - 0.189),
        };
        Mat4::from_axis_angle(axis, flex * self.close)
    }
}

pub fn fits(size: Vec3, kind: Part) -> bool {
    size.x <= 0.89 && size.z <= 0.432 && size.y <= 0.46 && !kind.spec().tow
}

fn berth(m: &Mount, bottom: f32, hold: Hold, side: f32) -> Vec3 {
    m.matrix()
        .inverse()
        .transform_point3(hold.start(side) + Vec3::Y * bottom)
        - SOCKET
}

impl Grip {
    pub fn draw(
        self,
        gpu: &mut Gpu,
        book: &Catalog,
        mount: &Mount,
        matrix: Mat4,
        lod: u8,
        ppm: f32,
        hold: Hold,
    ) -> Arm {
        let key = self.kind.key();
        let size = Vec3::from(book.envelopes[key]);
        let ratio = mount.scale / 0.858;
        let cpu = self.kind == Part::Cpu && (ratio - 1.).abs() < 0.01;
        // The bare processor fits the jaws. Other small parts travel below
        // a lifting eye. Heavy loads stay with the vehicle's observed tow rig.
        let base = if cpu { 0.022 } else { 0.097 * ratio + size.y };
        let portable = fits(size, self.kind) && hold.feed() && mount.slot.starts_with("shoulder");
        let bottom = if portable { base } else { 0.022 };
        let dock = portable.then(|| berth(mount, bottom, hold, if self.lane == 0 { -1. } else { 1. }));
        let arm = Arm::new(self, mount.at[2].signum(), bottom, dock);
        if ppm * mount.scale < 16. || mount.scale < 0.44 || !portable {
            return arm;
        }
        let root = matrix * Mat4::from_translation(SOCKET);
        let part = root * arm.socket * Mat4::from_scale(Vec3::splat(1. / mount.scale));
        let translate = |x, y, z| Mat4::from_translation(Vec3::new(x, y, z));
        let steel = Vec3::new(0.255, 0.276, 0.326);
        let ochre = Vec3::new(0.87, 0.45, 0.092);
        let cube = |gpu: &mut Gpu, frame: Mat4, at: Vec3, d: Vec3, c: Vec3| {
            gpu.draw(
                &Key::Cube,
                frame * Mat4::from_translation(at) * Mat4::from_scale(d),
                c,
                6.,
                1.,
            );
        };
        // A pair of broken rails at the near lip leave space under the rim
        // for the pads. Their reference is fixed while the wrist rises.
        if self.elapsed < 12. {
            let level = 1. - ease(self.elapsed, 5., 12.);
            let extent = size.x * 0.64 + 0.97;
            let edge = root * Mat4::from_translation(START) * Mat4::from_scale(Vec3::splat(1. / mount.scale));
            let ground = -0.67;
            let top = ground + (-bottom - ground) * level;
            for sign in [-1., 1.] {
                let z = sign * size.z * 0.245;
                cube(
                    gpu,
                    edge,
                    Vec3::new(extent * 0.5 - size.x * 0.27, top - 0.034, z),
                    Vec3::new(extent, 0.068, (size.z * 0.22).min(0.069)),
                    steel,
                );
            }
            let support = edge * translate(0.244, ground - 0.105, 0.);
            let pile = Key::model("pile-1", 0);
            gpu.draw(
                &pile,
                support * Mat4::from_scale(Vec3::new(0.28, (top - ground + 0.09) / 1.49, 0.177)),
                Vec3::ONE,
                0.,
                1.,
            );
        }
        // Hand off to the bed only after the wrist arrives at its first roller.
        if self.elapsed < 43. {
            let holder = part;
            if !cpu {
                cube(gpu, holder, Vec3::ZERO, LUG * ratio, ochre);
                cube(
                    gpu,
                    holder,
                    Vec3::new(0., -0.058 * ratio, 0.),
                    Vec3::new(0.093, 0.076, 0.083) * ratio,
                    steel,
                );
                cube(
                    gpu,
                    holder,
                    Vec3::new(0., -0.098 * ratio, 0.),
                    Vec3::new(size.x * 0.84, 0.028, size.z * 0.78),
                    steel,
                );
                for sign in [-1., 1.] {
                    cube(
                        gpu,
                        holder,
                        Vec3::new(0., -0.097 * ratio - size.y * 0.49, sign * size.z * 0.389),
                        Vec3::new((size.x * 0.16).min(0.057), size.y, 0.018),
                        ochre,
                    );
                }
            }
            gpu.draw(
                &Key::model(key, if ppm * size.x > 40. { lod.min(1) } else { 0 }),
                holder * translate(0., -bottom, 0.),
                Vec3::ONE,
                0.,
                1.,
            );
        }
        arm
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn floor_holds_its_current_position_when_a_transfer_reverses() {
        let mut d = Deployment::initial(false);
        d.set(true, 12, 27.);
        assert_eq!(d.sample(11., false), 0.);
        assert_eq!(d.sample(13., true), 1.);
        let mid = d.sample(21., false);
        assert!(mid > 0. && mid < 1.);
        d.set(false, 21, 27.);
        assert_eq!(mid, d.sample(21., false));
        assert_eq!(d.sample(31., false), 0.);
        d.set(true, 42, 27.);
        assert_eq!(d.sample(92., false), 1.);
        assert_eq!(Deployment::initial(true).sample(1048., false), 1.);
    }
    #[test]
    fn a_clock_can_close_the_grip_but_cannot_complete_a_transfer() {
        let mut transfer = Transfer {
            kind: Part::Cpu,
            item: 74,
            lane: 0,
            begin: 10,
            due: 70,
            received: None,
        };
        let held = transfer.sample(81.);
        assert_eq!(held.reach, 1.);
        assert_eq!(held.close, 1.);
        assert_eq!(held.elapsed, 0.);
        transfer.confirm(72, 66);
        assert_eq!(transfer.sample(72.).elapsed, 2.);
        assert_eq!(transfer.sample(157.).reach, 0.);
    }
    #[test]
    fn support_height_changes_only_with_observed_stock() {
        let mut level = Level {
            most: 11,
            left: 11,
            previous: 1.,
            changed: 120,
        };
        level.count(180, 3);
        assert_eq!(level.height(180.), 1.);
        assert!(level.height(186.) > level.height(195.));
        assert_eq!(level.height(195.), level.height(250.));
        level.count(254, 3);
        assert_eq!(level.height(255.), level.height(250.));
    }
    #[test]
    fn actual_manipulator_meets_the_processor_rim_in_all_lods() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets");
        let catalog = Catalog::read();
        for lod in 0..=2 {
            let model = Key::model("manipulator", lod).load(&root, &catalog).unwrap();
            let hand = Arm::new(
                Grip {
                    item: 7,
                    lane: 0,
                    kind: Part::Cpu,
                    reach: 1.,
                    close: 1.,
                    elapsed: 14.,
                },
                -1.,
                0.022,
                None,
            );
            let processor =
                Mat4::from_translation(SOCKET) * hand.socket * Mat4::from_scale(Vec3::splat(1. / 0.858));
            let mut transforms = Vec::new();
            let mut pads = 0;
            for n in &model.nodes {
                let t = n.parent.map_or(model.origin, |i| transforms[i]) * n.local * hand.joint(&n.name);
                transforms.push(t);
                if n.name.starts_with("Finger ") && n.name.ends_with(".3") {
                    let relative = processor.inverse() * t;
                    let best = n
                        .range
                        .clone()
                        .map(|idx| {
                            let point = model.vertices[model.triangles[idx as usize] as usize].position;
                            let p = relative.transform_point3(point.into());
                            let delta = p.abs() - LUG * 0.5;
                            delta.max(Vec3::ZERO).length() + delta.max_element().min(0.)
                        })
                        .fold(f32::MAX, f32::min);
                    eprintln!("LOD {lod} {} closest to processor box {best} m", n.name);
                    assert!(best.abs() < 0.008);
                    pads += 1;
                }
            }
            assert_eq!(pads, 3);
        }
    }
    #[test]
    fn tip_and_cargo_move_together_on_both_shoulders() {
        let mut max_error = 0f32;
        use Part::*;
        let catalog = Catalog::read();
        for m in [
            catalog.assemble(w22_protocol::catalog::STARTER).unwrap(),
            catalog
                .assemble(&[HullL, Manipulator, Manipulator, Wave, Cpu, Cell])
                .unwrap(),
        ] {
            assert!(m.hold.feed());
            for mount in m.stations.iter().filter(|p| p.key == "manipulator") {
                let side = mount.at[2].signum();
                for bottom in [0.022, 0.217, 0.486, 0.556] {
                    for dock in [
                        None,
                        Some(berth(mount, bottom, m.hold, side)),
                        Some(berth(mount, bottom, m.hold, -side)),
                    ] {
                        for step in 0..=320 {
                            let elapsed = step as f32 * 0.25;
                            let arm = Arm::new(
                                Grip {
                                    lane: 0,
                                    item: 7,
                                    kind: Part::Cpu,
                                    reach: 1.,
                                    close: 1.,
                                    elapsed,
                                },
                                side,
                                bottom,
                                dock,
                            );
                            let mut wrist = arm.joint("Link 1");
                            for i in 0..3 {
                                let shift = LENGTH[i] * Vec2::from_angle(HOME[i]);
                                wrist = wrist
                                    * Mat4::from_translation(shift.extend(0.))
                                    * arm.joint(["Link 2", "Link 3", "Wrist"][i]);
                            }
                            let tool = wrist.transform_point3((PALM * Vec2::from_angle(HOME[3])).extend(0.));
                            let target = arm.socket.transform_point3(Vec3::ZERO);
                            max_error = max_error.max(target.distance(tool));
                            let tangent =
                                wrist.transform_vector3(Vec2::from_angle(HOME[3] + FRAC_PI_2).extend(0.));
                            assert!(tangent.distance(arm.socket.x_axis.truncate()) < 1e-5);
                            if (43.0..=50.).contains(&elapsed)
                                && let Some(place) = dock
                            {
                                assert!(target.distance(place) < 1e-5);
                            }
                            assert!(
                                target.distance(tool) < 0.00005,
                                "disconnected grip at {elapsed} {side} {bottom}: {tool:?} {target:?}"
                            );
                            for j in 1..=3 {
                                for i in 1..=3 {
                                    let name = format!("Finger {j}.{i}");
                                    let r = arm.joint(&name);
                                    assert!((r.determinant() - 1.).abs() < 1e-5);
                                    assert_ne!(r, Mat4::IDENTITY);
                                }
                            }
                        }
                    }
                }
            }
        }
        eprintln!("maximum grasp offset {max_error} m at unit scale");
    }
}
