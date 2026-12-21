//! Run one trip to each known starting deposit. An optional id and directory
//! save a single visible-side log for the offscreen renderer. No fixture state.
//! cargo run -p w22-core --example haul -- 482731 [2008 OUTPUT]
use std::{env, fs, path::PathBuf};
use w22_core::{
    protocol::{
        math::*,
        orders::{Op, Order},
        state::TaskKind,
    },
    world::World,
};
fn main() {
    let mut args = env::args().skip(1);
    let seed = args.next().map(|s| s.parse().unwrap()).unwrap_or(482731);
    let only: Option<Id> = args.next().map(|s| s.parse().unwrap());
    let record = args.next().map(PathBuf::from);
    if let Some(path) = &record {
        assert!(only.is_some());
        fs::create_dir_all(path).unwrap()
    }
    let base = World::new(seed, 2).unwrap();
    let v = base.view(0);
    let id = v.units[0].body.id;
    println!("seed,deposit,label,elapsed,parts,trailers,lifts,delivered,remaining,wait");
    for pile in v.piles.iter().filter(|p| only.is_none_or(|i| i == p.id)) {
        let mut w = base.clone();
        let order = Order {
            repeat: Some(false),
            ..Order::new(Op::Collect).one(id).target(pile.id)
        };
        let mut peak = (0, 0);
        let mut ended = None;
        let mut first = None;
        let mut marks = Vec::new();
        w.submit(0, &order).unwrap();
        loop {
            if let Some(dir) = &record {
                let view = w.view(0);
                let bytes = serde_json::to_vec(&view).unwrap();
                fs::write(dir.join(format!("{:05}.json", w.tick)), bytes).unwrap()
            }
            let u = w.unit(id).unwrap();
            let counts = (u.cargo.iter().filter(|k| !k.tow).count(), u.train().count());
            if record.is_some() && marks.last().is_none_or(|(_, k)| *k != counts) {
                println!(
                    "cargo t={} parts={} tail={} {:?} ",
                    w.tick,
                    counts.0,
                    counts.1,
                    u.train().map(|t| t.kind).collect::<Vec<_>>()
                );
                marks.push((w.tick, counts));
            }
            peak.0 = peak.0.max(counts.0);
            peak.1 = peak.1.max(counts.1);
            if u.has(TaskKind::Unload) {
                first.get_or_insert(w.tick);
            }
            if u.program.is_none() {
                let finish = ended.get_or_insert(w.tick);
                let yard = &w.players[0].reception;
                if yard.flights.is_empty()
                    && yard.parked.is_empty()
                    && (record.is_none() || w.tick >= *finish + 2 * HZ)
                {
                    break;
                }
            }
            if w.tick >= 180 * HZ || w.finished.is_some() {
                break;
            }
            w.advance(&[vec![], vec![]]);
        }
        let p = &w.players[0];
        let u = w.unit(id).unwrap();
        let lifts: Vec<_> = p
            .log
            .iter()
            .filter(|e| e.code == "DELIVERED")
            .map(|e| (e.tick, e.value))
            .collect();
        println!(
            "{seed},{},{},{},{},{},{},{},{},{:?}",
            pile.id,
            pile.label,
            ended.unwrap_or(w.tick),
            peak.0,
            peak.1,
            lifts.len(),
            p.stats.gathered,
            u.cargo.len(),
            u.blocked
        );
        if !u.cargo.is_empty() {
            let origin = p.center.at;
            let nearby = w
                .field
                .blocks
                .iter()
                .filter(|b| b.at.dist(u.body.at) < 60000)
                .map(|b| (b.id, b.at.x - origin.x, b.at.y - origin.y, b.w, b.d))
                .collect::<Vec<_>>();
            eprintln!(
                "stuck: {} at {} {} heading {} pile {:?} route {:?} wait {:?} train {:?} nearby {:?}",
                pile.id,
                u.body.at.x - origin.x,
                u.body.at.y - origin.y,
                u.body.heading,
                (pile.at.x - origin.x, pile.at.y - origin.y),
                u.queue.first().map(|t| t
                    .route
                    .iter()
                    .map(|a| (a.x - origin.x, a.y - origin.y))
                    .collect::<Vec<_>>()),
                u.queue.first().map(|t| t.wait),
                u.train()
                    .map(|a| (a.kind, a.at.x - origin.x, a.at.y - origin.y, a.heading))
                    .collect::<Vec<_>>(),
                nearby
            );
        }
        if record.is_some() {
            eprintln!(
                "first {first:?} lifts {lifts:?} blocked {:?} at {:?}, queue {:?}",
                u.blocked, u.body.at, u.queue
            );
            assert!(ended.is_some() && !lifts.is_empty() && u.cargo.is_empty() && p.stats.cycles == 1);
        }
    }
}
