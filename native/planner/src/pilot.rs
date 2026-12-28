//! Local opponent for practice. Has only the observations and orders of a player.
mod assault;
mod operations;
mod production;
use operations::{clear_lane, docked, link_plan, strike};
use std::collections::{BTreeMap, BTreeSet};
use w22_protocol::{
    catalog::*,
    math::*,
    orders::{Op, Order},
    state::*,
};

// Training uses the same restricted view, without hidden contacts, other
// players' warehouses, or access to the match's random draw streams.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Pilot {
    visited: BTreeSet<Id>,
    last: BTreeMap<Id, (i64, Pos, Id)>,
    objective: Option<Pos>,
    group: assault::Group,
}

fn exposed(v: &View, at: Pos) -> bool {
    v.contacts.iter().any(|c| {
        c.visible
            && c.body.at.range2(at) < sq(63000)
            && (c.body.weapon.is_some_and(|w| w != Weapon::Aa)
                || c.secondary.iter().any(|a| a.attached && a.weapon != Weapon::Aa))
    })
}

impl Pilot {
    fn gather(&mut self, v: &View, u: &Unit, underway: &mut BTreeSet<Id>) -> Option<Order> {
        let b = u.body;
        let order = |op| Order::new(op).one(b.id);
        if let Some(prog) = u.program {
            // A hovering carrier can reach the service radius over a roof.
            // Guide it to a clear landing before resuming the delivery.
            if b.air
                && prog.stage == Stage::Back
                && docked(v, u)
                && b.lift > 100
                && !u.has(TaskKind::Move)
                && u.cruise == Some(0)
                && b.at.dist(v.shop.receiving()) > 1500
            {
                return Some(Order {
                    z: Some(0),
                    ..order(Op::Move).at(v.shop.receiving())
                });
            }
            if prog.op == Op::Return || prog.op == Op::Deliver {
                return None;
            }
            if prog.op == Op::Collect
                && !b.air
                && matches!(prog.stage, Stage::Out | Stage::Inspect | Stage::Load)
                && v.site(prog.target).is_some_and(|s| s.zone == Zone::Center)
                && exposed(v, b.at)
            {
                return Some(order(if u.cargo.is_empty() {
                    Op::Return
                } else {
                    Op::Deliver
                }));
            }
            let data = self.last.entry(b.id).or_insert((v.tick, b.at, prog.target));
            if data.1.dist(b.at) > 2400
                || data.2 != prog.target
                || matches!(prog.stage, Stage::Load | Stage::Unload)
            {
                *data = (v.tick, b.at, prog.target)
            } else if v.tick - data.0 > 28 * HZ {
                self.visited.insert(prog.target);
                self.last.remove(&b.id);
                return Some(order(Op::Return));
            }
            return None;
        }
        if u.has(TaskKind::Move) || b.air && u.charging && u.energy * 100 < u.max_energy * 50 {
            return None;
        }
        if !u.cargo.is_empty() {
            return Some(order(Op::Deliver));
        }
        if let Some((_, _, prior)) = self.last.remove(&b.id) {
            self.visited.insert(prior);
        }
        let accessible = |at: Pos| {
            v.home.at.range2(at) < sq(42000)
                || v.units.iter().any(|d| {
                    d.linked
                        && d.component(Part::Locator)
                        && d.body.at.range2(at) < sq((d.sight() - 3200).max(0))
                })
        };
        // Send the tracked vehicle for the industrial components. Once a relay
        // covers the middle, it can also compete for the shared stockpile.
        let established = assault::established(v);
        let expedition = established && !b.air && v.tier > 0 && v.stats.gathered >= 240;
        let upgrade = established && !b.air && v.tier > 0 && v.stats.gathered >= 295;
        let pile = v
            .piles
            .iter()
            .filter(|s| {
                !s.empty
                    && !self.visited.contains(&s.id)
                    && !underway.contains(&s.id)
                    && !(established
                        && b.air
                        && matches!(
                            s.label.as_str(),
                            "Средний привод"
                                | "Среднее вооружение"
                                | "Детали конвейера"
                                | "Связь и шасси"
                                | "Комплект подъёмников"
                                | "Тяжёлое вооружение"
                                | "Тяжёлый корпус"
                                | "Тяжёлый привод"
                                | "Тяжёлые системы"
                        ))
                    && accessible(s.at)
                    && (s.at.range2(v.home.at) < sq(if upgrade { 139000 } else { 129000 })
                        || expedition && s.zone == Zone::Center && s.visible && !exposed(v, s.at))
            })
            .min_by_key(|s| {
                let industry = established && v.stats.gathered >= 125 && !b.air;
                let tier = match s.label.as_str() {
                    "Детали конвейера" if industry && v.tier == 0 => -5,
                    "Средний привод" if industry => -4,
                    "Связь и шасси" if industry => -3,
                    "Среднее вооружение" if industry => -2,
                    _ if expedition && s.zone == Zone::Center => -1,
                    "Комплект подъёмников" if upgrade && v.tier < 2 => -1,
                    "Тяжёлое вооружение" | "Тяжёлый привод" | "Тяжёлые системы" if upgrade => {
                        -1
                    }
                    "Тяжёлый корпус" if upgrade && u.hull == Hull::M => -1,
                    "Лёгкое вооружение" => 0,
                    "Ремонтный двор" => 1,
                    "Восточный привод" => 2,
                    "Ангар" | "Мастерская" | "Гусеницы" | "Западный привод" => {
                        3
                    }
                    "Стартовая" | "Лёгкий боезапас" | "Узел ходовой" => 4,
                    _ if s.dual => 5,
                    _ => 6,
                };
                (tier, s.at.range2(b.at), s.id)
            })?;
        underway.insert(pile.id);
        let mut trip = order(Op::Collect).target(pile.id);
        if pile.zone == Zone::Center {
            trip.repeat = Some(false);
            trip.filter = Some(vec![
                Part::Art,
                Part::AmmoArt,
                Part::AmmoHeavy,
                Part::ConveyorComponents,
            ]);
        } else if !u.filter.is_empty() {
            trip.filter = Some(vec![]);
        }
        Some(trip)
    }
    pub fn think(&mut self, v: &View) -> Vec<Order> {
        if v.eliminated || v.finished.is_some() {
            return vec![];
        }
        let mut out = Vec::new();
        let p = v.home.at;
        let known = v
            .contacts
            .iter()
            .filter(|c| c.body.is_center() && !v.defeated.contains(&c.body.side))
            .min_by_key(|c| c.body.at.range2(p));
        if let Some(mark) = known {
            self.objective = Some(mark.body.at)
        }
        if self
            .objective
            .is_some_and(|at| v.defeated.iter().any(|&i| v.deployment.home(i).at == at))
        {
            self.objective = None
        }
        // The size of the room and start geometry are public. Move towards
        // a potential start. FIRE still needs a current, visible contact.
        let goal = self.objective.unwrap_or_else(|| {
            (0..v.participants)
                .filter(|&i| i != v.side && !v.defeated.contains(&i))
                .map(|i| v.deployment.home(i).at)
                .min_by_key(|a| a.range2(p))
                .unwrap_or(p)
        });
        let (missing, gaps) = link_plan(v, goal, &mut out);
        let mut underway: BTreeSet<_> = v
            .units
            .iter()
            .filter_map(|u| u.program.map(|b| b.target))
            .collect();
        let fighters = v
            .units
            .iter()
            .filter(|u| u.body.weapon == Some(Weapon::Light) && u.linked)
            .count();
        let plan = assault::established(v).then(|| assault::Route::new(v, goal, gaps));
        if let Some(route) = &plan {
            self.group.assemble(v, route);
            production::build(v, missing, fighters, &mut out);
            assault::equip(v, &mut out);
        }
        for u in &v.units {
            if !u.linked
                || !u.online()
                || out
                    .iter()
                    .any(|o| o.op == Op::LoadId && o.units.contains(&u.body.id))
            {
                continue;
            }
            let b = u.body;
            if b.weapon.is_none() && u.component(Part::Manipulator) {
                if let Some(o) = self.gather(v, u, &mut underway) {
                    out.push(o)
                }
            } else if b.weapon.is_some() {
                if let Some(route) = &plan {
                    self.group.deploy(v, u, route, &mut out);
                } else {
                    strike(v, u, goal, gaps, &mut out)
                }
            }
        }
        if plan.is_none() {
            production::build(v, missing, fighters, &mut out);
        }
        for u in &v.units {
            if u.body.air || u.body.weapon.is_some() {
                clear_lane(v, u, &mut out);
            }
        }
        if let Some(job) = production::recycle(v, missing, fighters, &out) {
            out.push(job);
        }
        out.truncate(w22_protocol::wire::MAX_ORDERS);
        out
    }
}
