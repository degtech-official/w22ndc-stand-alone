//! Local opponent for practice. Has only the observations and orders of a player.
mod operations;
mod production;
use operations::{clear_lane, docked, link_plan, strike};
use std::collections::{BTreeMap, BTreeSet};
use w22_protocol::{
    catalog::*,
    math::*,
    orders::{Op, Order},
    state::*,
    terrain::Home,
};

// Training uses the same restricted view, without hidden contacts, other
// players' warehouses, or access to the match's random draw streams.
#[derive(Default)]
pub struct Pilot {
    visited: BTreeSet<Id>,
    last: BTreeMap<Id, (i64, Pos, Id)>,
    objective: Option<Pos>,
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
        let pile = v
            .piles
            .iter()
            .filter(|s| {
                !s.empty
                    && !self.visited.contains(&s.id)
                    && !underway.contains(&s.id)
                    && accessible(s.at)
                    && s.at.range2(v.home.at) < sq(129000)
            })
            .min_by_key(|s| {
                let tier = match s.label.as_str() {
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
        Some(order(Op::Collect).target(pile.id))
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
            .is_some_and(|at| v.defeated.iter().any(|&i| Home::new(i).at == at))
        {
            self.objective = None
        }
        // The size of the room and start geometry are public. Move towards
        // a potential start. FIRE still needs a current, visible contact.
        let goal = self.objective.unwrap_or_else(|| {
            (0..v.participants)
                .filter(|&i| i != v.side && !v.defeated.contains(&i))
                .map(|i| Home::new(i).at)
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
        for u in &v.units {
            if !u.linked || !u.online() {
                continue;
            }
            let b = u.body;
            if b.weapon.is_none() && u.component(Part::Manipulator) {
                if let Some(o) = self.gather(v, u, &mut underway) {
                    out.push(o)
                }
            } else if b.weapon.is_some() {
                strike(v, u, goal, gaps, &mut out)
            }
        }
        production::build(v, missing, fighters, &mut out);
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
