//! A training sortie is assembled from the player's actual machines.
//! The rally and fall-back points are public map geometry. Contacts, targets
//! and ammunition below come exclusively from this commander's projection.
use super::operations::{aside, fly, moving};
use std::collections::{BTreeMap, BTreeSet};
use w22_protocol::{
    carrying,
    catalog::{Part, Weapon},
    math::*,
    orders::{Op, Order},
    state::*,
};

pub(super) fn established(v: &View) -> bool {
    v.stats.cycles >= 3 && v.tick >= 180 * HZ
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Group {
    goal: Option<Pos>,
    committed: BTreeSet<Id>,
    waiting: BTreeMap<Id, i64>,
    cover: Option<Id>,
}

fn available(u: &Unit) -> bool {
    u.linked
        && u.online()
        && u.program.is_none()
        && u.body.weapon.is_some()
        && u.total_rounds() > 0
        && u.energy * 100 >= u.max_energy * 16
        && (!u.charging || u.energy * 100 >= u.max_energy * 40)
}

pub(super) struct Route {
    home: Pos,
    goal: Pos,
    middle: Pos,
    intercept: BTreeMap<Id, Pos>,
    posts: usize,
    forward: Pos,
    siege: bool,
    gaps: usize,
}
impl Route {
    pub fn new(v: &View, goal: Pos, gaps: usize) -> Self {
        let home = v.home.at;
        let middle = home.towards(goal, home.dist(goal) / 2);
        let posts = crate::relay::positions(home, goal);
        let forward = aside(posts.last().copied().unwrap_or(middle), home, goal, 23900);
        // Keep the main column moving. When the base is under fire,
        // call back nearby reinforcements along separate approaches.
        let mut intercept = BTreeMap::new();
        if let Some(c) = v
            .contacts
            .iter()
            .filter(|c| c.visible && c.body.weapon.is_some() && c.body.at.dist(home) <= 102000)
            .min_by_key(|c| (c.body.at.range2(home), c.body.id))
        {
            let urgent = v.center.hp < CENTER_HP && home.dist(c.body.at) < 91000;
            let mut guards: Vec<_> = v
                .units
                .iter()
                .filter(|u| {
                    available(u)
                        && u.body.at.dist(home) < if urgent { 205000 } else { 91000 }
                        && matches!(u.body.weapon, Some(Weapon::Light | Weapon::Medium))
                })
                .map(|u| (u.body.at.range2(c.body.at), u.body.id))
                .collect();
            guards.sort_unstable();
            let spot = home.towards(
                c.body.at,
                home.dist(c.body.at)
                    .clamp(11000, if urgent { 67000 } else { 35000 }),
            );
            for ((_, id), shift) in guards.into_iter().zip([0, 7800, -7800]) {
                intercept.insert(
                    id,
                    if shift == 0 {
                        spot
                    } else {
                        aside(spot, home, c.body.at, shift)
                    },
                );
                if !urgent {
                    break;
                }
            }
        }
        Self {
            home,
            intercept,
            goal,
            middle,
            gaps,
            forward,
            siege: v.tier > 0 && (v.stats.lost >= 4 || v.stats.gathered >= 340),
            posts: posts.len() + 1,
        }
    }
    fn rally(&self, id: Id) -> Pos {
        let spread = (id % 9 - 4) * 4800;
        if self.siege && self.gaps <= 2 {
            aside(
                self.goal.towards(self.home, 157000),
                self.home,
                self.goal,
                30000 + spread,
            )
        } else {
            aside(self.middle, self.home, self.goal, 15500 + spread / 2)
        }
    }
}

impl Group {
    pub(super) fn assemble(&mut self, v: &View, r: &Route) {
        if self.goal != Some(r.goal) {
            self.goal = Some(r.goal);
            self.committed.clear();
            self.waiting.clear();
        }
        let ready = |id: Id| v.unit(id).is_some_and(available);
        self.committed.retain(|&id| ready(id));
        // At first the light groups contest the middle. Once the workshop
        // has armour, avoid feeding aircraft one at a time into a defended base.
        self.waiting
            .retain(|&id, _| ready(id) && v.unit(id).is_some_and(|u| u.body.at.dist(r.rally(id)) < 42000));
        for u in &v.units {
            let b = u.body;
            if !available(u) || b.weapon == Some(Weapon::Aa) || self.committed.contains(&b.id) {
                continue;
            }
            if b.at.dist(r.goal)
                < if r.siege {
                    124000
                } else {
                    r.middle.dist(r.goal) - 44000
                }
            {
                self.committed.insert(b.id);
            } else if b.at.dist(r.rally(b.id)) < 39000 {
                self.waiting.entry(b.id).or_insert(v.tick);
            }
        }
        let count = self.waiting.len();
        let age = self.waiting.values().min().map_or(0, |t| v.tick - *t);
        let guns = self
            .waiting
            .keys()
            .filter_map(|&id| v.unit(id))
            .filter(|u| !u.body.air)
            .count();
        let go = if r.siege {
            (guns >= 2 && count >= 4)
                || (guns >= 1 && count >= 6)
                || (age >= 84 * HZ && (guns > 0 || count >= 4))
                || age >= 120 * HZ
        } else {
            count >= if self.committed.is_empty() { 2 } else { 3 } || age >= 24 * HZ || guns > 0
        };
        if r.gaps <= 1 && go {
            self.committed.extend(self.waiting.keys().copied());
            self.waiting.clear();
        }
        // A gun covering the last post can repeatedly shoot down an unarmed
        // scout before it settles. A fighter with a locator can bridge that
        // single hop while the rest of the flight advances.
        if r.gaps != 1 {
            self.cover = None;
        } else if self.cover.is_none_or(|id| !self.committed.contains(&id)) {
            self.cover = v
                .units
                .iter()
                .filter(|u| self.committed.contains(&u.body.id) && u.component(Part::Locator) && u.body.air)
                .min_by_key(|u| (u.body.at.range2(r.forward), u.body.id))
                .map(|u| u.body.id);
        }
    }

    pub(super) fn deploy(&self, v: &View, u: &Unit, r: &Route, out: &mut Vec<Order>) {
        let b = u.body;
        let Some(weapon) = b.weapon else { return };
        if u.program.is_some() {
            return;
        }
        if u.total_rounds() == 0
            && (u.has(TaskKind::Reload) || u.cargo.iter().any(|k| carrying::field_stock(u, u, k.id).is_ok()))
        {
            return;
        }
        if !available(u) {
            super::operations::strike(v, u, r.goal, r.gaps, out);
            return;
        }
        if weapon == Weapon::Aa {
            // The on-board radar acquires aircraft independently.
            let post = r.home.towards(r.goal, 24500);
            send(u, aside(post, r.home, r.goal, -15500), out);
            return;
        }
        if weapon == Weapon::Art {
            if self.committed.contains(&b.id) {
                barrage(v, u, r, out);
            } else if r.gaps <= r.posts / 2 {
                send(u, r.rally(b.id), out);
            }
            return;
        }
        // A visible combat drone is an immediate danger to the formation.
        // Leave unarmed vehicles to automatic fire when the centre is in reach.
        let visible = v
            .contacts
            .iter()
            .filter(|c| c.visible && !v.defeated.contains(&c.body.side));
        let near_center = visible.clone().find(|c| {
            c.body.is_center() && c.body.at == r.goal && b.at.dist(r.goal) <= u.reach + c.body.radius
        });
        let danger = visible
            .filter(|c| {
                !c.body.is_center()
                    && c.body.weapon.is_some()
                    && u.stations().any(|a| {
                        a.weapon.can_target(c.body.air && c.body.lift > 0)
                            && a.barrel(u).is_some()
                            && a.rounds(u) > 0
                            && b.at.range2(c.body.at) <= sq(a.weapon.spec().reach + c.body.radius)
                    })
            })
            .min_by_key(|c| (c.body.hp, b.at.range2(c.body.at), c.body.id));
        if let Some(mark) = danger.or(near_center) {
            if !u
                .queue
                .iter()
                .any(|t| t.kind == TaskKind::Fire && t.target == mark.body.id)
            {
                out.push(Order::new(Op::Attack).one(b.id).target(mark.body.id));
            }
            return;
        }
        if let Some(&at) = r.intercept.get(&b.id) {
            if b.at.dist(at) > 6500 && moving(u).is_none_or(|t| t.to.is_none_or(|p| at.dist(p) > 14000)) {
                out.push(if b.air {
                    fly(b.id, at)
                } else {
                    Order::new(Op::Move).one(b.id).at(at)
                });
            }
            return;
        }
        if self.cover == Some(b.id) {
            if b.at.dist(r.forward) > 2100 && moving(u).is_none_or(|t| t.to != Some(r.forward)) {
                out.push(fly(b.id, r.forward));
            }
            return;
        }
        if moving(u).is_some_and(|t| t.wait != Wait::Traffic) {
            return;
        }
        if self.committed.contains(&b.id) {
            let spread = (b.id % 9 - 4) * 3800;
            let (distance, lateral) = match weapon {
                Weapon::Heavy => (81500, 22000 + spread),
                Weapon::Medium | Weapon::Precision => (37300, 11600 + spread),
                _ => (23400, spread),
            };
            send(
                u,
                aside(r.goal.towards(r.home, distance), r.home, r.goal, lateral),
                out,
            )
        } else if r.gaps <= r.posts / 2 {
            send(u, r.rally(b.id), out);
        }
    }
}

fn send(u: &Unit, at: Pos, out: &mut Vec<Order>) {
    let b = u.body;
    if b.at.dist(at) < 2500 || moving(u).is_some_and(|t| t.to == Some(at) || t.wait != Wait::Traffic) {
        return;
    }
    out.push(if b.air {
        fly(b.id, at)
    } else {
        Order::new(Op::Move).one(b.id).at(at)
    });
}

fn barrage(v: &View, u: &Unit, r: &Route, out: &mut Vec<Order>) {
    let b = u.body;
    if u.has(TaskKind::Salvo) || u.has(TaskKind::Reload) {
        return;
    }
    // The target has to be in current line of sight. A live ground
    // defender can be shelled from outside the range of its own gun.
    let mark = v
        .contacts
        .iter()
        .filter(|c| {
            c.visible
                && (!c.body.air || c.body.lift == 0)
                && !v.defeated.contains(&c.body.side)
                && (c.body.weapon.is_some() || c.body.is_center())
                && (36000..=u.reach).contains(&b.at.dist(c.body.at))
                && v.units.iter().any(|d| {
                    d.linked
                        && d.online()
                        && d.component(Part::Locator)
                        && d.body.at.dist(c.body.at) <= d.sight()
                })
                && !v
                    .units
                    .iter()
                    .any(|d| d.linked && !d.body.air && d.body.at.dist(c.body.at) < 9500)
        })
        .min_by_key(|c| {
            (
                !c.body.is_center(),
                !c.modules.contains(&Part::AntiAir),
                c.body.hp,
                c.body.id,
            )
        });
    if let Some(c) = mark {
        if u.loaded && v.tick >= u.ready {
            out.push(Order::new(Op::Salvo).one(b.id).at(c.body.at));
        }
    } else if r.gaps <= 1 {
        let post = r.goal.towards(r.home, 92600);
        send(u, aside(post, r.home, r.goal, 16500), out);
    }
}

// Choose a specific, unreserved magazine. The core will check the load and
// later perform the exchange. No ammo is created by the opponent.
pub(super) fn equip(v: &View, out: &mut Vec<Order>) {
    let mut taken = BTreeSet::new();
    for order in out.iter() {
        taken.extend(order.items.iter().copied());
        taken.insert(order.item);
    }
    for u in &v.units {
        if let Some(p) = u.program.filter(|p| p.op == Op::LoadId) {
            taken.insert(p.work.item);
        }
    }
    for u in &v.units {
        let b = u.body;
        if !matches!(b.weapon, Some(Weapon::Art | Weapon::Medium | Weapon::Heavy))
            || !available(u)
            || b.at.dist(v.home.at) > 32000
            || !u.idle()
            || !u.cargo.is_empty()
            || u.systems.metal > 0
            || !u.component(Part::Manipulator)
            || u.shot > 0
        {
            continue;
        }
        let Some(loaded) = u.magazine() else { continue };
        if let Some(k) = v.warehouse.iter().find(|k| {
            k.kind == loaded.kind
                && k.acceptable()
                && k.rounds > 0
                && !taken.contains(&k.id)
                && carrying::fits(u, **k, 0)
        }) {
            taken.insert(k.id);
            out.push(Order {
                item: k.id,
                ..Order::new(Op::LoadId).one(b.id)
            });
        }
    }
}
