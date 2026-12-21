//! Stress a normal workshop while an opposing training pilot advances.
//! All changes go through the two players' order batches. The audit never
//! feeds the opposing player's observations back into a decision.
use std::collections::BTreeSet;
use w22_core::{
    protocol::{
        math::*,
        orders::{Op, Order},
        state::{TaskKind, View},
    },
    world::World,
};
use w22_orders::pilot::Pilot;

fn audit(w: &World, ids: &BTreeSet<Id>) -> (usize, usize, usize) {
    let mut found = BTreeSet::new();
    let mut record = |id| {
        if ids.contains(&id) {
            assert!(found.insert(id), "duplicate item {id} at {}", w.tick);
            true
        } else {
            false
        }
    };
    let stock = w.players[0].warehouse.iter().filter(|k| record(k.id)).count();
    let riding = w
        .units
        .iter()
        .flat_map(|u| &u.cargo)
        .filter(|k| record(k.id))
        .count();
    let yard = &w.players[0].reception;
    let riding = riding
        + yard
            .flights
            .iter()
            .flat_map(|f| &f.items)
            .filter(|k| record(k.id))
            .count()
        + yard.parked.iter().filter(|w| record(w.item.id)).count();
    let ground = w
        .piles
        .iter()
        .flat_map(|s| s.items())
        .filter(|k| record(k.id))
        .count();
    assert_eq!(found.len(), ids.len(), "missing cargo at {}", w.tick);
    (stock, riding, ground)
}

/// Choose vulnerable transports only from current, visible observations.
/// Keep the normal production, scouting and relay decisions in the pilot.
fn interdict(v: &View, orders: &mut Vec<Order>) {
    for u in &v.units {
        let b = u.body;
        if !u.linked || !u.online() || b.weapon.is_none() || u.rounds() == 0 {
            continue;
        }
        let Some(c) = v
            .contacts
            .iter()
            .filter(|c| c.visible && c.body.trailer.is_some() && c.body.at.dist(b.at) < u.reach + 17000)
            .min_by_key(|c| (c.body.at.range2(b.at), c.body.id))
        else {
            continue;
        };
        orders.retain(|o| !o.units.contains(&b.id));
        if !u
            .queue
            .iter()
            .any(|t| t.kind == TaskKind::Fire && t.target == c.body.id)
        {
            orders.push(Order::new(Op::Attack).one(b.id).target(c.body.id));
        }
    }
}

pub fn run(mut w: World, drivers: [Id; 2], delay: i64, focus: bool) {
    let mut opponent = Pilot::default();
    let start = w.tick + delay * HZ;
    let mut ids = BTreeSet::new();
    let mut stopped = None;
    let mut resume = None;
    let mut firing = None;
    let mut hits = 0;
    let mut hits_loaded = 0;
    let mut unload = 0;
    let mut delivered = 0;
    let mut lost = 0;
    let mut last_action = 0;
    let mut peak = [0; 2];
    let mut outcomes = Vec::new();
    let mut refused = 0;
    let mut damaged = BTreeSet::new();
    while w.finished.is_none() && w.tick < start + 190 * HZ {
        let enemy = if w.tick % HZ == 0 {
            let observation = w.projection(1, false);
            let mut orders = opponent.think(&observation);
            if focus {
                interdict(&observation, &mut orders)
            }
            orders
        } else {
            vec![]
        };
        let mut own = vec![];
        if w.tick == start {
            for (driver, pile) in drivers.into_iter().zip([2025, 2036]) {
                own.push(super::mine(driver, pile))
            }
        }
        let v = w.projection(0, false);
        if w.tick >= start && stopped.is_none() {
            for id in drivers {
                if let Some(unit) = v.unit(id)
                    && unit.linked
                    && unit.online()
                    && !unit.cargo.is_empty()
                    && unit.queue.iter().any(|t| t.kind == TaskKind::Unload && t.lifted)
                {
                    own.push(Order::new(Op::Stop).one(id));
                    stopped = Some((w.tick, id, unit.cargo.len(), v.warehouse.len()));
                    break;
                }
            }
        } else if let Some((tick, id, _, before)) = stopped
            && w.tick >= tick + HZ * 2
            && resume.is_none()
            && let Some(unit) = v.unit(id)
            && unit.linked
            && unit.online()
            && !unit.cargo.is_empty()
        {
            assert!(v.warehouse.len() >= before);
            own.push(Order::new(Op::Deliver).one(id));
            resume = Some(w.tick)
        }
        let receipts = w.input(&[own, enemy]);
        refused += receipts[1].iter().filter(|r| r.as_str() != "OK").count();
        outcomes.extend(receipts[0].iter().map(|r| (w.tick, r.clone())));
        for _ in 0..BATCH {
            let losses = w.players[0].stats.lost;
            let warehouse = w.players[0].warehouse.len();
            let damage = w.players[1].stats.damage;
            let prior = w.tick;
            let carried = drivers.map(|id| w.unit(id).map(|u| u.cargo.len()));
            w.step();
            if w.tick == prior {
                break;
            }
            if w.players[1].stats.damage > damage {
                firing.get_or_insert(w.tick);
            }
            if w.tick < start {
                continue;
            }
            let new_loss = w.players[0].stats.lost > losses;
            if new_loss {
                lost += 1
            }
            let new_stock = w.players[0].warehouse.len() > warehouse;
            if new_stock {
                unload += 1;
                delivered += w.players[0].warehouse.len() - warehouse;
                last_action = w.tick;
            }
            for (i, id) in drivers.iter().enumerate() {
                let after = w.unit(*id);
                if let Some(size) = carried[i]
                    && after.is_none_or(|u| u.systems.last_hit.as_ref().is_some_and(|h| h.tick == w.tick))
                {
                    hits += 1;
                    damaged.insert(*id);
                    if size > 0 {
                        hits_loaded += 1
                    }
                }
                if let Some(u) = after {
                    peak[i] = peak[i].max(u.train().count());
                    ids.extend(u.cargo.iter().map(|k| k.id));
                }
            }
            if new_stock || new_loss {
                audit(&w, &ids);
            }
        }
    }
    let (warehouse, riding, ground) = audit(&w, &ids);
    assert_eq!(warehouse, delivered);
    println!(
        "seed={} start={start} end={} first_damage={firing:?} damage_ticks={hits} with_cargo={hits_loaded} victims={damaged:?} losses={lost} refused={refused}",
        w.seed, w.tick
    );
    println!("orders={outcomes:?} cancelled={stopped:?} resumed={resume:?} peak={peak:?}");
    println!(
        "unique={} accounted={} stock={warehouse} aboard={riding} wrecks={ground} lifts={unload} last_delivery={last_action}",
        ids.len(),
        warehouse + riding + ground
    );
}
