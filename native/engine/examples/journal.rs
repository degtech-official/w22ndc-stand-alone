//! Author a public, fixed journal using only ordinary side projections and
//! validated orders. Replay must not need a bot, renderer or wall clock.
use w22_core::{
    protocol::{math::*, orders::*},
    verification::FINAL_TICK,
    world::World,
};
use w22_orders::pilot::Pilot;

fn main() {
    let mut w = World::new(482731, 4).unwrap();
    let mut pilots: [Pilot; 4] = std::array::from_fn(|_| Pilot::default());
    let mut history = Vec::new();
    for _ in 0..FINAL_TICK / BATCH {
        assert!(w.finished.is_none());
        let tick = w.tick;
        let mut batch = vec![vec![]; 4];
        if tick % HZ == 0 {
            for (side, pilot) in pilots.iter_mut().enumerate() {
                let v = w.projection(side, false);
                if v.eliminated {
                    continue;
                }
                if tick < 900 * HZ && side < 2 {
                    batch[side].extend(pilot.think(&v))
                }
                if tick == 0 && side >= 2 {
                    let p = v.piles.iter().find(|p| p.label == "Ремонтный двор").unwrap();
                    batch[side].push(Order::new(Op::Collect).one(v.units[0].body.id).target(p.id));
                }
                if tick % (90 * HZ) == 0 {
                    if let Some(u) = v
                        .units
                        .iter()
                        .find(|u| u.linked && u.body.air && u.body.weapon.is_none())
                    {
                        let id = u.body.id;
                        batch[side].push(Order::new(Op::Scan).one(id));
                        if side >= 2 {
                            let x = v.home.sx * if tick % (180 * HZ) == 0 { -12000 } else { 9500 };
                            batch[side].push(Order {
                                z: Some(16000),
                                ..Order::new(Op::Move)
                                    .one(id)
                                    .at(v.home.at.offset(x, -19000 * v.home.sy))
                            });
                        }
                    }
                }
            }
            if batch.iter().any(|r| !r.is_empty()) {
                let mut probe = w.clone();
                for (side, row) in batch.iter_mut().enumerate() {
                    row.retain(|c| probe.submit(side, c).is_ok())
                }
            }
        }
        let receipts = w.advance(&batch);
        assert!(
            receipts.iter().flatten().all(|s| s == "OK"),
            "{tick} {receipts:?}"
        );
        if batch.iter().any(|r| !r.is_empty()) {
            history.push((tick, batch))
        }
    }
    for p in &w.players {
        eprintln!("side {}: {:?}", p.side, p.stats);
    }
    assert!(w.players.iter().any(|p| p.stats.damage > 0));
    println!("[");
    let last = history.len() - 1;
    for (i, pair) in history.iter().enumerate() {
        println!(
            "{}{}",
            serde_json::to_string(pair).unwrap(),
            if i == last { "" } else { "," }
        );
    }
    println!("]");
}
