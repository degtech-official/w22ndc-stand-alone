//! Offline analysis of training matches, starting with an empty workshop.
//! cargo run --release -p w22-core --example pressure -- 2 482731 2400 mirror
//! Use "gather" for a player relying only on the client's default collector,
//! or "hold" to keep the first side's fleet near home. Outputs NDJSON.
//! The observer logs outcomes. Only the side's own View reaches each policy.
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;
use w22_core::{
    protocol::{
        math::*,
        orders::{Op, Order},
        state::*,
    },
    world::World,
};
use w22_orders::{harvest::Harvest, pilot::Pilot};

#[derive(Default)]
struct Seat {
    pilot: Pilot,
    collection: Harvest,
}

impl Seat {
    fn orders(&mut self, v: &View, mode: &str) -> Vec<Order> {
        if mode == "gather" {
            return self.collection.step(v, &BTreeSet::new(), |_| true);
        }
        let mut orders = self.pilot.think(v);
        if mode == "hold" {
            orders.retain(|o| {
                if o.op != Op::Move && o.op != Op::AttackMove {
                    return true;
                }
                match (o.x, o.y) {
                    (Some(x), Some(y)) => v.home.at.dist(pt(x, y)) <= 80000,
                    _ => false,
                }
            });
        }
        orders
    }
}

fn snapshot(w: &World, side: usize) -> Value {
    let p = &w.players[side];
    let mut stock = BTreeMap::new();
    for k in p.warehouse.iter().filter(|k| k.acceptable()) {
        *stock.entry(k.kind.key()).or_insert(0_u32) += 1;
    }
    let units = w
        .units
        .iter()
        .filter(|u| u.body.side == side)
        .map(|u| {
            let b = u.body;
            let doing = u
                .program
                .map(|p| format!("{:?}", p.stage))
                .or_else(|| u.queue.first().map(|t| format!("{:?}", t.kind)));
            json!({"id":b.id,"kind":b.weapon,"name":u.name,"hp":b.hp,"x":b.at.x/1000,"y":b.at.y/1000,
            "home":b.at.dist(p.center.at)/1000,"linked":u.linked,"online":u.online(),"orders":doing,
            "fuel":u.energy*100/u.max_energy.max(1),"ammo":u.rounds(),"trips":u.trips,"cargo":u.cargo.len(),
            "block":u.blocked,"to":u.queue.iter().find_map(|q|q.to),"shots":u.shot,"air":b.air})
        })
        .collect::<Vec<_>>();
    json!({"stats":p.stats,"hp":p.center.hp,"side":side,"stock":stock,"tier":p.tier,"lines":p.lines.len(),
         "warehouse":p.warehouse.len(),"metal":p.metal,"electronics":p.electronics,
         "recycler":p.recycler.is_some(),"units":units,"out":p.eliminated,
         "active":p.jobs().map(|j|(&j.op,j.kind,&j.name,j.blocked)).collect::<Vec<_>>()})
}

fn main() {
    let mut args = std::env::args().skip(1);
    let sides: usize = args.next().unwrap().parse().unwrap();
    let seed: u64 = args.next().unwrap().parse().unwrap();
    let seconds: i64 = args.next().unwrap().parse().unwrap();
    let mode = args.next().unwrap_or_else(|| "mirror".into());
    assert!(matches!(mode.as_str(), "mirror" | "hold" | "gather"));
    let start = Instant::now();
    let mut w = World::new(seed, sides).unwrap();
    let mut seats: Vec<_> = (0..sides).map(|_| Seat::default()).collect();
    let mut pending = vec![vec![]; sides];
    let mut hp = vec![CENTER_HP; sides];
    let mut seq = vec![0; sides];
    let mut contact = vec![false; sides];
    let mut owners = BTreeMap::new();
    let mut known = BTreeSet::new();
    let mut decision_us = Vec::new();
    let mut invalid = BTreeMap::new();
    let mut count = 0;
    println!("{}", json!({"config":[sides,seed,seconds,&mode],"hz":HZ}));
    while w.finished.is_none() && w.tick < seconds * HZ {
        let now = w.tick;
        if now % (30 * HZ) == 0 {
            let hash = if now % (60 * HZ) == 0 {
                Some(format!("{:02x?}", w.digest()).replace([',', ' ', '[', ']'], ""))
            } else {
                None
            };
            println!(
                "{}",
                json!({"tick":now,"hash":hash,"frame":(0..sides).map(|s|snapshot(&w,s)).collect::<Vec<_>>()})
            );
        }
        for (i, s) in seats.iter_mut().enumerate() {
            pending[i].clear();
            let who = if i == 0 { mode.as_str() } else { "mirror" };
            let step = if who == "gather" { 2 * BATCH } else { HZ };
            if now % step != 0 || w.players[i].eliminated {
                continue;
            }
            let v = w.projection(i, false);
            let visible = v.contacts.iter().filter(|c| c.visible).count();
            if contact[i] != (visible > 0) {
                println!("{}", json!({"tick":now,"contact":[i,visible]}));
                contact[i] = visible > 0;
            }
            let at = Instant::now();
            let orders = s.orders(&v, who);
            if who != "gather" {
                decision_us.push(at.elapsed().as_micros())
            }
            for o in &orders {
                if o.op == Op::Attack {
                    assert!(v.contact(o.target).is_some_and(|c| c.visible));
                }
            }
            pending[i] = orders;
        }
        let effects = w.fx;
        let receipts = w.advance(&pending);
        for (i, (orders, results)) in pending.iter().zip(receipts).enumerate() {
            assert_eq!(results.len(), orders.len());
            for (o, code) in orders.iter().zip(results) {
                count += 1;
                if code != "OK" {
                    *invalid.entry(format!("{:?}:{}", o.op, code)).or_insert(0) += 1;
                }
                println!("{}", json!({"tick":now,"order":[i,code,o]}));
            }
        }
        for u in &w.units {
            let b = u.body;
            if known.insert(b.id) {
                owners.insert(b.id, b.side);
                println!(
                    "{}",
                    json!({"tick":w.tick,"join":[b.side,b.id,&u.name,b.weapon,b.at]})
                );
            }
        }
        for fx in w.effects.iter().rev().take_while(|f| f.effect.id > effects) {
            let f = &fx.effect;
            if matches!(f.kind, EffectKind::Shot) {
                println!(
                    "{}",
                    json!({"tick":f.tick,"shot":[owners.get(&f.source),f.source,f.hit,f.weapon,f.at,f.end]})
                );
            }
        }
        for p in &w.players {
            let i = p.side;
            if hp[i] != p.center.hp {
                hp[i] = p.center.hp;
                println!("{}", json!({"tick":w.tick,"center":[i,hp[i]]}));
            }
            if seq[i] != p.sequence {
                for e in p.log.iter().rev().take_while(|e| e.id > seq[i]) {
                    println!(
                        "{}",
                        json!({"tick":e.tick,"event":[i,&e.code,e.object,e.value,&e.detail]})
                    );
                }
                seq[i] = p.sequence;
            }
        }
    }
    decision_us.sort_unstable();
    println!(
        "{}",
        json!({"tick":w.tick,"frame":(0..sides).map(|s|snapshot(&w,s)).collect::<Vec<_>>(),
        "result":w.finished,"elapsed":start.elapsed().as_secs_f64(),"orders":count,"rejected":invalid,
        "decisions_p95_us":decision_us.get(decision_us.len()*95/100)})
    );
}
