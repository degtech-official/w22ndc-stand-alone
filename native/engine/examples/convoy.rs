//! Two full collection runs to one workshop, from a normal start and assembly.
//! cargo run -p w22-core --example convoy -- 482731 [first_site second_site delay_seconds]
//! cargo run -p w22-core --example convoy -- 482731 fire 450
//! cargo run -p w22-core --example convoy -- 482731 intercept 450
#[path = "support/attack.rs"]
mod attack;
use std::collections::BTreeSet;
use w22_core::{
    protocol::{
        catalog::{Part, defaults},
        math::{BATCH, HZ, Id},
        orders::{Op, Order},
        state::{TaskKind, Wait},
    },
    world::World,
};
use w22_orders::selection::{Locks, choose};

fn mine(unit: Id, site: Id) -> Order {
    Order {
        repeat: Some(false),
        ..Order::new(Op::Collect).one(unit).target(site)
    }
}
fn advance(w: &mut World) {
    w.advance(&[vec![], vec![]]);
}

fn main() {
    let mut args = std::env::args().skip(1);
    let seed = args.next().map(|s| s.parse().unwrap()).unwrap_or(482731);
    let mut base = World::new(seed, 2).unwrap();
    let first = base.view(0).units[0].body.id;
    base.submit(0, &mine(first, 2005)).unwrap();
    while base.unit(first).unwrap().program.is_some() && base.tick < 120 * HZ {
        advance(&mut base)
    }
    let project = &defaults()[1];
    let v = base.view(0);
    let build = choose(project, &v.warehouse, v.tier, &Locks::new())
        .order(project)
        .unwrap();
    base.submit(0, &build).unwrap();
    while base.tick < 180 * HZ && base.players[0].stats.built == 0 {
        advance(&mut base)
    }
    assert_eq!(base.players[0].stats.built, 1);
    let v = base.view(0);
    let second = v
        .units
        .iter()
        .find(|u| u.body.id != first && u.component(Part::Manipulator))
        .unwrap()
        .body
        .id;
    while !base.unit(second).unwrap().idle() && base.tick < 200 * HZ {
        advance(&mut base)
    }
    let start = base.tick;
    let original = base.view(0).warehouse;
    let pairs = if let Some(task) = args.next() {
        if task == "fire" || task == "intercept" {
            let delay = args.next().map(|s| s.parse().unwrap()).unwrap_or(450);
            attack::run(base, [first, second], delay, task == "intercept");
            return;
        }
        let p: Id = task.parse().unwrap();
        let q: Id = args.next().unwrap().parse().unwrap();
        let delay = args.next().map(|s| s.parse().unwrap()).unwrap_or(0);
        vec![(p, q, delay)]
    } else {
        vec![
            (2008, 2034, 0),
            (2034, 2008, 29),
            (2034, 2038, 0),
            (2038, 2034, 0),
            (2034, 2036, 0),
            (2036, 2034, 0),
            (2025, 2031, 0),
            (2031, 2025, 0),
            (2027, 2034, 15),
            (2025, 2036, 0),
            (2038, 2025, 0),
            (2036, 2038, 12),
            (2034, 2034, 0),
            (2031, 2031, 0),
            (2000, 2001, 0),
            (2008, 2008, 0),
        ]
    };
    println!(
        "seed,first,second,delay,done_tick,items_1,items_2,carts_1,carts_2,queued_ticks,deliveries,elapsed_1,elapsed_2,wait_1,wait_2"
    );
    for (p, q, delay) in pairs {
        let mut w = base.clone();
        let mut peaks = [0; 2];
        let mut haul = [0; 2];
        let mut ends = [0; 2];
        let mut waited = 0;
        let mut ids = BTreeSet::new();
        let at = start + delay * HZ;
        w.submit(0, &mine(first, p)).unwrap();
        loop {
            let since = w.tick - start;
            if w.tick == at {
                w.submit(0, &mine(second, q)).unwrap();
            }
            let mut active = 0;
            let mut queued = false;
            for (i, id) in [first, second].into_iter().enumerate() {
                let u = w.unit(id).unwrap();
                peaks[i] = peaks[i].max(u.train().count());
                haul[i] = haul[i].max(u.cargo.len());
                ids.extend(u.cargo.iter().map(|k| k.id));
                for t in &u.queue {
                    if t.kind == TaskKind::Unload && t.running {
                        active += 1
                    }
                    if matches!(t.wait, Wait::Carrier | Wait::Berth) {
                        queued = true
                    }
                }
                if (i == 0 || w.tick >= at) && u.program.is_none() && ends[i] == 0 {
                    ends[i] = since;
                }
                assert_eq!(u.train().count(), u.cargo.iter().filter(|k| k.tow).count());
                if !u.cargo.is_empty() {
                    assert!(w22_core::protocol::carrying::haul_margin(u) >= 0);
                }
            }
            let yard = &w.players[0].reception;
            assert!(active <= w.players[0].shop.lanes.len() * 2);
            if queued {
                waited += BATCH;
            }
            if (ends.iter().all(|n| *n > 0) && yard.parked.is_empty() && yard.flights.is_empty())
                || since >= 190 * HZ
                || w.finished.is_some()
            {
                break;
            }
            advance(&mut w)
        }
        let v = w.view(0);
        let count = v.warehouse.len() - original.len();
        let total = v
            .warehouse
            .iter()
            .map(|k| k.id)
            .chain(v.units.iter().flat_map(|u| u.cargo.iter().map(|k| k.id)))
            .collect::<BTreeSet<_>>();
        assert_eq!(total.len(), ids.len() + original.len());
        let physical = v.warehouse.len() + v.units.iter().map(|u| u.cargo.len()).sum::<usize>();
        assert_eq!(physical, total.len(), "duplicate serial");
        assert!(ids.is_subset(&total) && original.iter().all(|k| total.contains(&k.id)));
        if ends.iter().all(|&n| n > 0) {
            assert_eq!(count, ids.len(), "lost cargo");
            assert!(
                v.units
                    .iter()
                    .all(|u| u.cargo.is_empty() && u.train().next().is_none())
            );
        }
        let waiting = |id| {
            w.unit(id)
                .unwrap()
                .queue
                .first()
                .map(|t| t.wait)
                .unwrap_or(Wait::None)
        };
        println!(
            "{seed},{p},{q},{delay},{},{},{},{},{},{waited},{count},{},{},{:?},{:?}",
            w.tick - start,
            haul[0],
            haul[1],
            peaks[0],
            peaks[1],
            ends[0],
            ends[1],
            waiting(first),
            waiting(second)
        );
    }
}
