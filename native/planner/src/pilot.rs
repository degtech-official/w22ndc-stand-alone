use crate::{
    relay,
    selection::{Locks, choose},
};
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

fn has(stock: &[Item], items: &[Part]) -> bool {
    let mut have = [0; 42];
    for k in stock.iter().filter(|k| k.acceptable()) {
        have[k.kind as usize] += 1
    }
    items.iter().all(|&k| {
        let n = &mut have[k as usize];
        *n -= 1;
        *n >= 0
    })
}
fn salvage_order(v: &View) -> Option<Order> {
    if v.recycler.is_none()
        || v.recycler.as_ref()?.job.is_some()
        || v.queue.iter().any(|j| matches!(j.op, Op::Make | Op::Scrap))
    {
        return None;
    }
    let needed = Part::AmmoLight.spec();
    let supply = v
        .warehouse
        .iter()
        .filter(|k| k.kind == Part::AmmoLight && k.acceptable())
        .count();
    if supply >= 8 {
        return None;
    }
    if v.metal >= needed.metal && v.electronics >= needed.electronics {
        return Some(Order::new(Op::Make).part(Part::AmmoLight));
    }
    let missing_metal = v.metal < needed.metal;
    let spare = v
        .warehouse
        .iter()
        .filter(|k| {
            !k.kind.spec().unique
                && (!k.acceptable()
                    || matches!(
                        k.kind,
                        Part::AntiAir
                            | Part::AmmoAa
                            | Part::Contact
                            | Part::Drop
                            | Part::PlateLight
                            | Part::Tool
                            | Part::GunMedium
                    )
                    || v.warehouse
                        .iter()
                        .filter(|p| p.kind == k.kind && p.acceptable())
                        .take(6)
                        .count()
                        > 5
                        && k.kind != Part::AmmoLight)
        })
        .max_by_key(|k| {
            let (m, e) = salvage(k);
            (
                (if missing_metal { m } else { e }) * 1000 / k.kind.spec().cut,
                k.id,
            )
        })?;
    Some(Order {
        item: spare.id,
        ..Order::new(Op::Scrap)
    })
}

impl Pilot {
    fn gather(&mut self, v: &View, u: &Unit, underway: &mut BTreeSet<Id>) -> Option<Order> {
        let b = u.body;
        let order = |op| Order::new(op).one(b.id);
        if let Some(prog) = u.program {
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
        if u.has(TaskKind::Move) {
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
                !s.empty && !self.visited.contains(&s.id) && !underway.contains(&s.id) && accessible(s.at)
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
        let chain = relay::positions(p, goal);
        let surveyors = v
            .units
            .iter()
            .filter(|u| u.body.air && u.body.weapon.is_none() && u.component(Part::Locator))
            .collect::<Vec<_>>();
        let mut connected = 0;
        for (i, u) in surveyors.iter().enumerate() {
            let dest = if i == 0 {
                p.offset(v.home.sx * 3000, -v.home.sy * 6100)
            } else if let Some(&next) = chain.get(i - 1) {
                next
            } else {
                continue;
            };
            if !u.linked {
                continue;
            }
            if u.body.at.dist(dest) > 1600 {
                if !u.has(TaskKind::Move) && (i == 0 || i - 1 == connected) {
                    out.push(Order {
                        z: Some(24000),
                        ..Order::new(Op::Move).one(u.body.id).at(dest)
                    });
                }
            } else if i != 0 && i - 1 == connected {
                connected += 1
            }
        }
        let mut underway: BTreeSet<_> = v
            .units
            .iter()
            .filter_map(|u| u.program.map(|b| b.target))
            .collect();
        let fighters = v
            .units
            .iter()
            .filter(|u| u.body.weapon == Some(Weapon::Light))
            .count();
        for u in &v.units {
            if !u.linked || u.energy == 0 {
                continue;
            }
            let b = u.body;
            let order = |op| Order::new(op).one(b.id);
            if b.weapon.is_none() && u.component(Part::Manipulator) {
                if let Some(o) = self.gather(v, u, &mut underway) {
                    out.push(o)
                }
            } else if b.weapon.is_some() {
                let by_bay = v.shop.lanes.iter().any(|l| l.at.dist(b.at) < 15000);
                if u.rounds() + u.reserve() == 0 || u.energy * 100 < u.max_energy * 16 {
                    if !by_bay && !u.has(TaskKind::Move) && u.program.is_none() {
                        out.push(order(Op::Return))
                    }
                    continue;
                }
                if by_bay && u.energy * 100 < u.max_energy * 24 || connected < chain.len() {
                    continue;
                }
                if let Some(target) = known.filter(|c| c.visible && b.at.dist(c.body.at) < u.reach + 5800) {
                    if u.target != target.body.id && !u.has(TaskKind::Fire) {
                        out.push(order(Op::Attack).target(target.body.id))
                    }
                } else if !u.has(TaskKind::Move) && b.at.dist(goal) > 29000 {
                    let spread = (b.id % 9 - 4) * 3300;
                    let dest = goal
                        .towards(p, 18500)
                        .offset(spread, -spread * v.home.sx * v.home.sy);
                    out.push(order(Op::Move).at(dest));
                }
            }
        }
        if let Some(order) = salvage_order(v) {
            out.push(order)
        }
        if v.lines.iter().any(|l| l.job.is_none())
            && !v.queue.iter().any(|j| !matches!(j.op, Op::Make | Op::Scrap))
        {
            let projects = defaults();
            let mut plans = Vec::new();
            if !v.units.iter().any(|u| u.component(Part::Manipulator)) {
                plans.push(projects[1].clone())
            }
            if surveyors.len() <= chain.len() {
                plans.push(projects[0].clone());
                let mut heavy = projects[0].clone();
                heavy.parts[0] = Part::HullS;
                heavy.name = "Связной S".into();
                plans.push(heavy)
            }
            if fighters < 10 {
                plans.push(projects[2].clone())
            }
            if v.recycler.is_none() && has(&v.warehouse, RECYCLER) {
                out.push(Order::new(Op::InstallRecycler))
            } else if let Some(order) = plans
                .iter()
                .find_map(|b| choose(b, &v.warehouse, v.tier, &Locks::new()).order(b).ok())
            {
                out.push(order)
            }
        }
        out.truncate(32);
        out
    }
}
