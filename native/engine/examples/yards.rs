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
    advance(&mut w, build - TRANSFER_TICKS);
    frames(&w, out, "built");
    advance(&mut w, TRANSFER_TICKS / 2);
    frames(&w, out, "half");
    advance(&mut w, TRANSFER_TICKS - TRANSFER_TICKS / 2);
    frames(&w, out, "exit");
    advance(&mut w, HZ * 2);
    frames(&w, out, "outside");
    for s in 0..4 {
        let here = w.view(s);
        let mut count = 0;
        for u in here.units.iter().filter(|u| u.hull == Hull::L) {
            let start = here.shop.gate_for(count, Hull::L);
            assert_eq!(u.body.at.x, start.x);
            assert!(u.body.at.y.abs() < start.y.abs() - 5900);
            assert!(u.body.travel > 5900);
            count += 1;
        }
        assert_eq!(count, BAY_LIMIT);
    }
    println!("Verified 20 independent deliveries at tick {}", w.tick);
}
