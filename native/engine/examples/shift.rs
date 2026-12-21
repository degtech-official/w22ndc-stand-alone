//! Several collectors returning to the same workshop. Uses the normal start,
//! production, radio coverage and physical movement. Read only audit of cargo.
use std::collections::BTreeSet;
use w22_core::{
    protocol::{
        catalog::{Part, defaults},
        math::*,
        orders::{Op, Order},
        state::{TaskKind, Trailer, Unit, Wait},
    },
    world::World,
};
use w22_orders::selection::{Locks, choose};

fn run(w: &mut World, limit: i64, done: impl Fn(&World) -> bool) {
    let end = w.tick + limit * HZ;
    while !done(w) && w.tick < end {
        w.advance(&[vec![], vec![]]);
    }
    assert!(done(w), "time limit at tick {}", w.tick);
}

fn load(id: Id, site: Id) -> Order {
    Order {
        repeat: Some(false),
        ..Order::new(Op::Collect).one(id).target(site)
    }
}

fn start(seed: u64, n: usize) -> World {
    let mut w = World::new(seed, 2).unwrap();
    let first = w.view(0).units[0].body.id;
    for site in [2005, 2006, 2007, 2002]
        .into_iter()
        .take(if n == 3 { 1 } else { 4 })
    {
        w.submit(0, &load(first, site)).unwrap();
        run(&mut w, 145, |w| w.unit(first).unwrap().idle());
    }
    let project = &defaults()[1];
    let berth = w.view(0).shop.lanes[0].exit;
    for i in 1..n {
        let v = w.view(0);
        let job = choose(project, &v.warehouse, v.tier, &Locks::new())
            .order(project)
            .unwrap();
        w.submit(0, &job).unwrap();
        run(&mut w, 45, |w| w.players[0].stats.built as usize == i);
        let id = w.view(0).units.last().unwrap().body.id;
        run(&mut w, 30, |w| w.unit(id).unwrap().idle());
        let target = berth.offset(-3800 * (n - i) as i64, -10000);
        w.submit(0, &Order::new(Op::Move).one(id).at(target)).unwrap();
        run(&mut w, 35, |w| w.unit(id).unwrap().idle());
    }
    w
}

fn clearances(w: &World, u: &Unit) {
    let b = u.body;
    let mut pivot = offset_at(b.at, b.heading, -b.radius);
    let mut heading = b.heading;
    for (i, t) in u.train().enumerate() {
        let half = Trailer::shape(t.kind).0;
        assert!(t.at.dist(pivot).abs_diff(half + 1150) < 8);
        assert!(delta(t.heading, heading).abs() <= 6850);
        let (points, width) = t.sections();
        for p in points {
            assert!(w22_core::space::legal(p, width, &w.field.blocks));
            assert!(p.range2(b.at) >= sq(width + b.radius));
            assert!(!u.train().take(i).any(|x| x.touches(p, width)));
            for v in &w.units {
                let c = v.body;
                if c.id == b.id || c.air || c.hp <= 0 || c.riding != 0 {
                    continue;
                }
                assert!(p.range2(c.at) >= sq(width + c.radius));
                assert!(!v.train().any(|a| a.touches(p, width)));
            }
        }
        pivot = offset_at(t.at, t.heading, -half);
        heading = t.heading;
    }
}

fn trial(mut w: World, routes: &[Id], mode: &str) {
    let before = w.view(0);
    let ids: Vec<_> = before
        .units
        .iter()
        .filter(|u| u.component(Part::Manipulator))
        .map(|u| u.body.id)
        .collect();
    assert_eq!(routes.len(), ids.len());
    let mut all = BTreeSet::new();
    let mut peak = 0;
    let mut wait = 0;
    let mut blocked = 0;
    let mut concurrent = 0;
    for (&id, &site) in ids.iter().zip(routes) {
        assert!(before.site(site).is_some());
        w.submit(0, &load(id, site)).unwrap();
    }
    loop {
        let mut working = 0;
        let mut queued = 0;
        let mut active = 0;
        let mut traffic = false;
        for &id in &ids {
            let u = w.unit(id).unwrap();
            clearances(&w, u);
            all.extend(u.cargo.iter().map(|k| k.id));
            peak = peak.max(u.train().count());
            assert_eq!(u.train().count(), u.cargo.iter().filter(|k| k.tow).count());
            working += usize::from(u.program.is_some());
            active += usize::from(u.queue.iter().any(|q| q.kind == TaskKind::Unload && q.running));
            queued += usize::from(
                u.queue
                    .iter()
                    .any(|q| matches!(q.wait, Wait::Carrier | Wait::Berth)),
            );
            traffic |= u.blocked == Wait::Traffic;
        }
        let yard = &w.players[0].reception;
        assert!(active <= w.players[0].shop.lanes.len() * 2);
        concurrent = concurrent.max(queued + active);
        if (working == 0 && yard.parked.is_empty() && yard.flights.is_empty())
            || w.tick >= before.tick + 240 * HZ
        {
            break;
        }
        if traffic {
            blocked += BATCH
        }
        if queued > 0 {
            wait += BATCH
        }
        w.advance(&[vec![], vec![]]);
    }
    let v = w.view(0);
    let mut unique: BTreeSet<_> = v.warehouse.iter().map(|k| k.id).collect();
    assert_eq!(unique.len(), v.warehouse.len());
    let mut idle = 0;
    for &id in &ids {
        let u = v.unit(id).unwrap();
        for k in &u.cargo {
            assert!(unique.insert(k.id))
        }
        if u.program.is_none() && u.cargo.is_empty() {
            idle += 1
        } else {
            eprintln!(
                "{} {} {mode} {} at {:?} {:?} {:?} {:?} {} carts {} items",
                v.seed,
                ids.len(),
                id,
                u.body.at,
                u.blocked,
                u.program.map(|b| (b.stage, b.target)),
                u.queue.first().map(|t| (t.wait, t.stuck)),
                u.train().count(),
                u.cargo.len()
            )
        }
    }
    if idle != ids.len() {
        let local = |p: Pos| (p.x - v.home.at.x, p.y - v.home.at.y);
        for u in &v.units {
            eprintln!(
                " {} {:?} r{} hdg{} {:?} links {:?}",
                u.body.id,
                local(u.body.at),
                u.body.radius,
                u.body.heading,
                u.queue
                    .first()
                    .map(|t| t.route.iter().copied().map(local).collect::<Vec<_>>()),
                u.train().map(|t| local(t.at)).collect::<Vec<_>>()
            );
        }
    }
    assert!(before.warehouse.iter().all(|k| unique.contains(&k.id)));
    assert!(all.is_subset(&unique));
    assert_eq!(before.warehouse.len() + all.len(), unique.len());
    println!(
        "{},{},{mode},{idle},{},{},{peak},{concurrent},{wait},{blocked},{}",
        v.seed,
        ids.len(),
        all.len(),
        v.warehouse.len() - before.warehouse.len(),
        w.tick - before.tick
    );
}

fn main() {
    println!(
        "seed,machines,routes,finished,picked,stored,max_wagons,queue,carrier_ticks,traffic_ticks,ticks"
    );
    let seeds: Vec<u64> = std::env::args().skip(1).map(|s| s.parse().unwrap()).collect();
    let seeds = if seeds.is_empty() {
        vec![482731, 0, 4294967296, u64::MAX]
    } else {
        seeds
    };
    for seed in seeds {
        for n in [3, 5] {
            let w = start(seed, n);
            for (name, route) in [
                ("single", [2034; 5]),
                ("short", [2008, 2000, 2009, 2001, 2004]),
                ("long", [2034, 2036, 2038, 2025, 2031]),
                ("cross", [2027, 2034, 2025, 2031, 2038]),
            ] {
                trial(w.clone(), &route[..n], name)
            }
        }
    }
}
