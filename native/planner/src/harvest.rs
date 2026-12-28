//! Desktop collection assistant. Only a fresh, disclosed observation can
//! start a trip. A completed trip must justify a new destination from scratch.
use std::collections::{BTreeMap, BTreeSet};
use w22_protocol::{
    carrying::{arms, haul_margin, load},
    catalog::{Item, Part},
    math::{BATCH, HZ, Id, Pos, sq},
    orders::{Op, Order},
    state::{Stage, Survey, Unit, View, Wait},
};

fn visible(v: &View, site: &Survey) -> bool {
    site.visible && !site.empty && site.seen >= v.tick - v.tick.rem_euclid(BATCH)
}

fn fits(u: &Unit, site: &Survey, hands: usize, margin: i64) -> bool {
    let towards_back =
        site.dual && (u.body.at.x - site.at.x) * site.front.x + (u.body.at.y - site.at.y) * site.front.y < 0;
    let can_take = |k: &Item, top: bool| {
        (top || hands >= 2 && k.grams <= 25000)
            && k.grams <= margin
            && (u.filter.is_empty() || u.filter.contains(&k.kind))
            && load(u, *k).is_some()
    };
    if hands == 0 {
        return false;
    }
    if site
        .top
        .as_ref()
        .is_some_and(|k| can_take(k, !towards_back || site.items.len() == 1 && !site.more))
    {
        return true;
    }
    // With no scan the other face is unknown. A stale tail from a previous
    // scan cannot override a new observation of the front.
    if site.items.is_empty() {
        return false;
    }
    let front = if site.reversed {
        site.items.last()
    } else {
        site.items.first()
    };
    if !site.more && front.map(|k| k.id) != site.top.map(|k| k.id) {
        return false;
    }
    let near = if towards_back == site.reversed {
        Some(0)
    } else if !site.more {
        Some(site.items.len() - 1)
    } else {
        None
    };
    site.items
        .iter()
        .enumerate()
        .any(|(i, k)| can_take(k, near == Some(i)))
}

#[derive(Clone, Copy)]
struct Trip {
    target: Id,
    since: i64,
    trips: i64,
    accepted: bool,
    position: Pos,
    moved: i64,
}
impl Trip {
    fn begin(u: &Unit, target: Id, now: i64) -> Self {
        Self {
            target,
            since: now,
            trips: u.trips,
            accepted: false,
            position: u.body.at,
            moved: now,
        }
    }
    fn owns(self, u: &Unit) -> bool {
        u.program
            .is_some_and(|p| p.assisted && p.op == Op::Collect && p.target == self.target)
    }
}

/// The same classification drives the automatic battle groups. Fitting a
/// manipulator to a combat unit for resupply does not make it a collector.
pub fn armed(u: &Unit) -> bool {
    u.body.weapon.is_some()
        || u.component(Part::Contact)
        || u.component(Part::Drop)
        || u.component(Part::Press)
}

#[derive(Default)]
struct State {
    setting: Option<bool>,
    resume: bool,
    trip: Option<Trip>,
    delay: i64,
    skipped: Vec<(Id, i64)>,
}

impl State {
    fn enabled(&self, u: &Unit) -> bool {
        self.setting.unwrap_or_else(|| !armed(u)) && (!u.held || self.resume)
    }
    fn avoid(&mut self, now: i64, target: Id) {
        self.skipped.retain(|&(id, until)| id != target && until > now);
        self.skipped.push((target, now + 30 * HZ));
    }
    fn nearest<'a>(&self, u: &Unit, visible: &[&'a Survey]) -> Option<&'a Survey> {
        let hands = arms(u);
        let margin = haul_margin(u);
        visible
            .iter()
            .copied()
            .filter(|s| !self.skipped.iter().any(|&(id, _)| id == s.id) && fits(u, s, hands, margin))
            .min_by_key(|s| (u.body.at.range2(s.at), s.id))
    }
    fn observe(&mut self, now: i64, u: &Unit) -> Option<Order> {
        let trip = self.trip.as_mut()?;
        if !trip.owns(u) {
            if u.program.is_some() || u.held && !self.resume || u.trips > trip.trips {
                self.trip = None;
            } else if trip.accepted || now - trip.since >= 2 * HZ {
                let target = trip.target;
                self.trip = None;
                self.avoid(now, target);
            }
            return None;
        }
        trip.accepted = true;
        self.resume = false;
        let stage = u.program?.stage;
        if matches!(stage, Stage::Back | Stage::Unload) {
            return None;
        }
        if u.body.at.range2(trip.position) >= sq(950) || stage != Stage::Out {
            trip.position = u.body.at;
            trip.moved = now;
        }
        let stuck = now - trip.moved >= 24 * HZ
            && matches!(u.blocked, Wait::Path | Wait::Drive | Wait::Slope | Wait::Traffic);
        let target = trip.target;
        if (self.enabled(u) && !stuck) || !u.linked || !u.online() {
            return None;
        }
        self.trip = None;
        self.delay = now + HZ;
        if stuck {
            self.avoid(now, target);
        }
        // Never cancel a compatible scan, gun task or the player's own trip.
        if !u.cargo.is_empty() {
            return Some(Order::new(Op::Deliver).one(u.body.id));
        }
        if let Some(task) = u.queue.iter().find(|t| t.cycle) {
            return Some(Order {
                command: task.id,
                ..Order::new(Op::Cancel).one(u.body.id)
            });
        }
        if stuck {
            self.resume = true;
        }
        Some(Order::new(Op::Hold).one(u.body.id))
    }
}

#[derive(Default)]
pub struct Harvest {
    state: BTreeMap<Id, State>,
    next: i64,
}

impl Harvest {
    pub fn initial(u: &Unit) -> bool {
        !armed(u) && !u.held
    }
    pub fn enabled(&self, u: &Unit) -> bool {
        self.state
            .get(&u.body.id)
            .map_or_else(|| Self::initial(u), |s| s.enabled(u))
    }
    // A snapshot carries preferences, not fresh clicks. Restoring an
    // enabled switch must not revoke a subsequent Stop or Hold order.
    pub fn restore(&mut self, settings: &[(Id, bool)]) {
        self.next = 0;
        for &(id, on) in settings {
            let state = self.state.entry(id).or_default();
            state.setting = Some(on);
            state.resume = false;
        }
    }
    pub fn toggle(&mut self, ids: &[Id], on: bool) {
        self.next = 0;
        for &id in ids {
            let state = self.state.entry(id).or_default();
            state.setting = Some(on);
            state.resume = on;
            state.skipped.clear();
            state.delay = 0;
        }
    }
    pub fn manual(&mut self, order: &Order, tick: i64) {
        for &id in &order.units {
            let state = self.state.entry(id).or_default();
            state.delay = tick + HZ;
            if order.op == Op::Filter {
                state.skipped.clear();
                continue;
            }
            state.trip = None;
            state.resume = false;
        }
    }
    pub fn step(&mut self, v: &View, reserved: &BTreeSet<Id>, allowed: impl Fn(Id) -> bool) -> Vec<Order> {
        if v.eliminated
            || v.finished.is_some()
            || v.crew.as_ref().is_some_and(|c| c.observer)
            || v.tick < self.next
        {
            return vec![];
        }
        self.next = v.tick + 2 * BATCH;
        let live: BTreeSet<_> = v.units.iter().map(|u| u.body.id).collect();
        self.state.retain(|id, _| live.contains(id));
        let mut visible_sites = None;
        let mut orders = Vec::new();
        for u in &v.units {
            let id = u.body.id;
            if !u.component(Part::Manipulator)
                || u.body.side != v.side
                || !allowed(id)
                || reserved.contains(&id)
            {
                continue;
            }
            if !u.held
                && let Some(s) = self.state.get_mut(&id)
            {
                s.resume = false;
            }
            // The assignment only avoids duplicate suggestions. Any commander
            // can toggle this machine or issue normal orders at any time.
            if let Some(crew) = &v.crew
                && (crew.commanders.is_empty()
                    || crew.commanders[id as usize % crew.commanders.len()].seat != crew.seat)
            {
                continue;
            }
            let state = self.state.entry(id).or_default();
            // The sender can leave while the truck is driving. Recover a
            // confirmed assisted trip, never an identical one-off manual order.
            if let Some(program) = u.program.filter(|p| p.assisted && p.op == Op::Collect)
                && state.delay <= v.tick
                && state.trip.is_none_or(|t| !t.owns(u))
            {
                state.trip = Some(Trip::begin(u, program.target, v.tick));
            }
            if let Some(cancel) = state.observe(v.tick, u) {
                orders.push(cancel);
            } else if state.enabled(u)
                && state.trip.is_none()
                && state.delay <= v.tick
                && u.linked
                && u.online()
                && u.body.riding == 0
                && u.program.is_none()
                && u.queue.is_empty()
                && u.guard == 0
                && u.cargo.is_empty()
                && u.systems.metal == 0
                && u.systems.electronics == 0
                && !(u.charging && u.energy * 2 < u.max_energy)
            {
                let sites = visible_sites
                    .get_or_insert_with(|| v.piles.iter().filter(|p| visible(v, p)).collect::<Vec<_>>());
                state.skipped.retain(|&(_, until)| until > v.tick);
                if let Some(p) = state.nearest(u, sites) {
                    state.trip = Some(Trip::begin(u, p.id, v.tick));
                    orders.push(Order {
                        repeat: Some(false),
                        assisted: true,
                        ..Order::new(Op::Collect).one(id).target(p.id)
                    });
                }
            }
            if orders.len() >= 8 {
                break;
            }
        }
        orders
    }
}
