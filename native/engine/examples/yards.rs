//! Generate player-visible frames for checking the workshop on every spawn.
//! Only the warehouse fixture is supplied here. All construction, allocation
//! of gates and motion are performed by normal game commands and simulation.
use std::{fs, path::Path};
use w22_core::{
    protocol::{catalog::*, math::*, orders::*, terrain::*},
    world::World,
};
fn provide(w: &mut World, side: usize, parts: &[Part]) -> Vec<Id> {
    let p = &mut w.players[side];
    let items = p.allocate(parts);
    let ids = items.iter().map(|k| k.id).collect();
    p.warehouse.extend(items);
    ids
}
fn frames(w: &World, out: &Path, name: &str) {
    for s in 0..4 {
        fs::write(
            out.join(format!("bay-{s}-{name}.json")),
            serde_json::to_vec(&w.view(s)).unwrap(),
        )
        .unwrap()
    }
}
fn advance(w: &mut World, dt: i64) {
    for _ in 0..dt {
        w.step()
    }
}
fn main() {
    let path = std::env::args_os().nth(1).expect("output directory");
    let out = Path::new(&path);
    fs::create_dir_all(out).unwrap();
    let mut w = World::new(482731, 4).unwrap();
    frames(&w, out, "1");
    for part in UPGRADE {
        for s in 0..4 {
            provide(&mut w, s, &[part]);
            w.players[s].install(w.tick);
        }
        advance(&mut w, 900);
    }
    for n in 2..=BAY_LIMIT {
        for s in 0..4 {
            provide(&mut w, s, EXTEND);
            w.submit(s, &Order::new(Op::Expand)).unwrap();
        }
        advance(&mut w, 24 * HZ);
        frames(&w, out, &n.to_string());
    }
    let tank = &defaults()[4];
    for s in 0..4 {
        for _ in 0..BAY_LIMIT {
            let ids = provide(&mut w, s, &tank.parts);
            w.submit(s, &Order::build(ids, tank.name.clone())).unwrap();
        }
    }
    let build = Hull::L.spec().build;
    let stay = build - TRANSFER_TICKS;
    let active = (w.tick + stay - 390).div_euclid(390) * 390 + 184 - w.tick;
    assert!((0..stay - 45).contains(&active));
    advance(&mut w, active);
    frames(&w, out, "working");
    advance(&mut w, stay - 22 - active);
    frames(&w, out, "raising");
    advance(&mut w, 22);
    frames(&w, out, "built");
    advance(&mut w, TRANSFER_TICKS / 2);
    frames(&w, out, "half");
    advance(&mut w, TRANSFER_TICKS - TRANSFER_TICKS / 2);
    frames(&w, out, "exit");
    // Check the whole trip. A heavy hull accelerates after delivery, then
    // brakes to a stop. Its final clearance is independent of the ramp time.
    for elapsed in 0..=HZ * 5 {
        for s in 0..4 {
            let p = &w.players[s];
            let mut count = 0;
            for u in w.units.iter().filter(|u| u.body.side == s && u.hull == Hull::L) {
                let start = p.shop.gate_for(count, Hull::L);
                let progress = (start.y - u.body.at.y) * p.shop.sy;
                assert_eq!(u.body.at.x, start.x);
                assert_eq!(u.body.travel, progress);
                assert!((0..=11500).contains(&progress));
                if elapsed == HZ * 2 {
                    assert!(progress > 5000 && progress < 6200);
                    assert!(u.systems.velocity > 0);
                }
                if elapsed == HZ * 5 {
                    assert!(progress >= 11498);
                    assert_eq!(u.systems.velocity, 0);
                    assert!(u.queue.is_empty());
                }
                count += 1;
            }
            assert_eq!(count, BAY_LIMIT);
        }
        if elapsed == HZ * 2 {
            frames(&w, out, "outside");
        }
        if elapsed != HZ * 5 {
            w.step()
        }
    }
    frames(&w, out, "parked");
    println!("Verified 20 independent deliveries at tick {}", w.tick);
}
