use w22_core::{
    deposits::Pile,
    protocol::{
        catalog::{Item, Part::*, STARTER},
        math::*,
        orders::{Op, Order},
        state::{HOIST_RETURN, Trailer, Unit, Wait, Zone},
    },
    world::World,
};

fn depot() -> World {
    let mut w = World::new(482731, 2).unwrap();
    let dock = w.players[0].shop.receiving();
    let u = &mut w.units[0];
    u.body.at = dock;
    u.body.heading = 9000;
    w
}
fn steps(w: &mut World, n: i64) {
    for _ in 0..n {
        w.step();
    }
}
fn deliveries(w: &World) -> Vec<(i64, Id, i64)> {
    w.players[0]
        .log
        .iter()
        .filter(|e| e.code == "DELIVERED")
        .map(|e| (e.tick, e.object, e.value))
        .collect()
}
fn check_links(u: &Unit) {
    let mut pivot = offset_at(u.body.at, u.body.heading, -u.body.radius);
    let mut heading = u.body.heading;
    let mut train = u.train();
    for k in u.cargo.iter().filter(|k| k.tow) {
        let t = train.next().expect("attached chassis");
        assert_eq!(t.kind, k.kind);
        let half = Trailer::shape(k.kind).0;
        assert!(t.at.dist(pivot).abs_diff(half + 1150) < 8);
        assert!(delta(t.heading, heading).abs() <= 6850);
        pivot = offset_at(t.at, t.heading, -half);
        heading = t.heading;
    }
    assert!(train.next().is_none());
}
#[test]
fn a_mixed_stack_returns_as_one_trip_and_every_lift_transfers_exactly_its_serials() {
    let mut w = depot();
    let u = &mut w.units[0];
    let id = u.body.id;
    u.body.at = u.body.at.offset(0, -19500);
    let pile = u.body.at.offset(0, 3870);
    let items = vec![
        Item::new(HullM, 91),
        Item::new(Cpu, 92),
        Item::new(HullL, 93),
        Item::new(Cell, 94),
    ];
    w.piles = vec![Pile::new(
        2999,
        pile,
        "Запчасти",
        Zone::Local,
        pt(0, -1),
        w.field.map.ground(pile),
        items,
    )];
    w.observe();
    w.submit(0, &Order::new(Op::Collect).one(id).target(2999))
        .unwrap();
    let mut loaded = false;
    let mut checkpoints = Vec::new();
    let mut entered = 0;
    let mut turns = 0;
    for _ in 0..4800 {
        w.step();
        let u = w.unit(id).unwrap();
        check_links(u);
        let serials = |a: &[Item]| a.iter().map(|k| k.id).collect::<Vec<_>>();
        let mut all = serials(w.piles[0].items());
        all.extend(serials(&u.cargo));
        all.extend(serials(&w.players[0].warehouse));
        all.sort();
        assert_eq!(all, vec![91, 92, 93, 94]);
        if u.train().count() == 2 {
            loaded = true;
            if u.body.turning != 0 {
                turns += 1
            }
        }
        let stock = &w.players[0].warehouse;
        if stock.len() != entered {
            assert!(stock.iter().all(|k| !k.tow));
            entered = stock.len();
            checkpoints.push(serials(stock));
        }
        if entered == 4 {
            break;
        }
    }
    let u = w.unit(id).unwrap();
    assert!(
        loaded,
        "at={:?} queue={:?} active={:?} total={} cargo={:?} log={:?}",
        u.body.at,
        u.queue,
        u.program,
        w.piles[0].items().len(),
        u.cargo,
        w.players[0].log
    );
    let lifts = deliveries(&w);
    assert_eq!(
        checkpoints,
        vec![vec![92, 94], vec![92, 93, 94], vec![91, 92, 93, 94]],
        "turns={turns} {:?}",
        w.players[0].log
    );
    let t = lifts[0].0;
    assert_eq!(
        lifts,
        vec![
            (t, id, 2),
            (t + HOIST_RETURN + 22, id, 1),
            (t + 2 * HOIST_RETURN + 45, id, 1)
        ]
    );
    assert_eq!(w.players[0].stats.gathered, 4);
    assert_eq!(w.players[0].stats.cycles, 1);
    assert_eq!(w.unit(id).unwrap().trips, 1);
    assert!(w.unit(id).unwrap().program.is_none());
}
fn hitch(u: &mut Unit, serial: Id) {
    let pivot = u.train().last().map_or_else(
        || offset_at(u.body.at, u.body.heading, -u.body.radius),
        |t| offset_at(t.at, t.heading, -Trailer::shape(t.kind).0),
    );
    let t = Trailer {
        kind: HullM,
        at: pivot.offset(0, -3150),
        heading: 9000,
    };
    if u.body.trailer.is_some() {
        u.wagons.push(t)
    } else {
        u.body.trailer = Some(t)
    }
    u.cargo.push(Item {
        tow: true,
        ..Item::new(HullM, serial)
    });
}
#[test]
fn a_dolly_cannot_leave_the_middle_of_the_train_or_lose_the_rear_in_a_pivot() {
    let mut w = depot();
    let u = &mut w.units[0];
    u.body.at = u.body.at.offset(0, -25000);
    let id = u.body.id;
    for part in 91..94 {
        hitch(u, part)
    }
    let start = u.body.at;
    let drop = |item| Order {
        item,
        ..Order::new(Op::DropCargo).one(id)
    };
    assert_eq!(w.submit(0, &drop(92)), Err("TAIL_FIRST"));
    let end = start.offset(16500, 4500);
    w.submit(0, &Order::new(Op::Move).one(id).at(end)).unwrap();
    let mut steered = false;
    for _ in 0..900 {
        w.step();
        let u = w.unit(id).unwrap();
        check_links(u);
        steered |= delta(u.body.heading, u.wagons.last().unwrap().heading).abs() > 1000;
    }
    let u = w.unit(id).unwrap();
    assert!(steered);
    assert!(u.body.at.dist(end) < 60, "{:?}", w.players[0].log);
    let at = u.train().last().unwrap().at;
    w.submit(0, &drop(93)).unwrap();
    w.step();
    assert_eq!(w.piles.last().unwrap().at, at);
    check_links(w.unit(id).unwrap());
    assert_eq!(w.unit(id).unwrap().train().count(), 2);
}
fn two_collectors() -> (World, Id, Id) {
    let mut w = depot();
    let u = &mut w.units[0];
    let first = u.body.id;
    hitch(u, 91);
    hitch(u, 92);
    u.cargo.push(Item::new(Cpu, 93));
    let at = u.body.at.offset(4800, 0);
    let p = &mut w.players[0];
    let kit = p.allocate(STARTER);
    let mut other = p.create_unit(kit, at, 9000, "Второй").unwrap();
    let second = other.body.id;
    assert!(p.near(&other));
    other.cargo.push(Item::new(Cell, 94));
    w.units.insert(2, other);
    (w, first, second)
}
#[test]
fn recharging_during_someone_elses_lift_does_not_preempt_the_crane() {
    let (mut w, first, second) = two_collectors();
    w.submit(0, &Order::new(Op::Deliver).one(first)).unwrap();
    steps(&mut w, 10);
    w22_core::power::drain(&mut w.units[0], i64::MAX);
    steps(&mut w, 30);
    assert_eq!(w.unit(first).unwrap().queue[0].wait, Wait::Power);
    w.submit(0, &Order::new(Op::Deliver).one(second)).unwrap();
    steps(&mut w, 23);
    assert!(w.unit(first).unwrap().online());
    assert_eq!(deliveries(&w), vec![(63, second, 1)]);
    steps(&mut w, 70);
    assert_eq!(deliveries(&w), vec![(63, second, 1), (133, first, 1)]);
}
#[test]
fn cancelling_after_the_pallet_keeps_every_trailer_and_does_not_skip_the_return_stroke() {
    let (mut w, first, second) = two_collectors();
    for id in [first, second] {
        w.submit(0, &Order::new(Op::Deliver).one(id)).unwrap();
    }
    steps(&mut w, 22);
    assert_eq!(w.unit(second).unwrap().queue[0].wait, Wait::Crane);
    assert!(deliveries(&w).is_empty());
    w.step();
    assert_eq!(deliveries(&w), vec![(23, first, 1)]);
    w.submit(0, &Order::new(Op::Stop).one(first)).unwrap();
    steps(&mut w, 69);
    assert_eq!(deliveries(&w), vec![(23, first, 1)]);
    w.step();
    assert_eq!(deliveries(&w), vec![(23, first, 1), (93, second, 1)]);
    check_links(w.unit(first).unwrap());
    assert_eq!(w.unit(first).unwrap().cargo.len(), 2);
    w.submit(0, &Order::new(Op::Return).one(first)).unwrap();
    steps(&mut w, 71);
    assert_eq!(w.unit(first).unwrap().cargo[0].id, 91);
    assert!(w.unit(first).unwrap().wagons.is_empty());
    assert_eq!(deliveries(&w).last(), Some(&(164, first, 1)));
}
#[test]
fn no_empty_pallet_before_a_chassis_and_the_raw_bin_uses_the_same_crane() {
    let mut w = depot();
    let u = &mut w.units[0];
    hitch(u, 91);
    let id = u.body.id;
    u.systems.metal = 156;
    w.submit(0, &Order::new(Op::Return).one(id)).unwrap();
    steps(&mut w, 23);
    assert_eq!(deliveries(&w), vec![(23, id, 1)]);
    assert!(w.unit(id).unwrap().body.trailer.is_none());
    w.submit(0, &Order::new(Op::UnloadRaw).one(id)).unwrap();
    steps(&mut w, HOIST_RETURN + 59);
    assert_eq!(w.unit(id).unwrap().systems.metal, 156);
    w.step();
    assert_eq!(w.unit(id).unwrap().systems.metal, 0);
}

#[test]
fn the_collector_can_turn_back_from_an_industrial_pile_without_jackknifing() {
    let mut w = World::new(482731, 2).unwrap();
    let v = w.view(0);
    let unit = v.units[0].body.id;
    let site = v.piles.iter().find(|p| p.label == "Промышленная № 01").unwrap();
    w.submit(
        0,
        &Order {
            repeat: Some(false),
            ..Order::new(Op::Collect).one(unit).target(site.id)
        },
    )
    .unwrap();
    let mut peak = 0;
    for _ in 0..(180 * HZ / BATCH) {
        w.advance(&[vec![], vec![]]);
        let u = w.unit(unit).unwrap();
        peak = peak.max(u.train().count());
        check_links(u);
        if u.program.is_none() {
            break;
        }
    }
    let u = w.unit(unit).unwrap();
    assert!(peak > 2);
    assert_eq!(u.trips, 1);
    assert!(
        u.cargo.is_empty() && u.train().next().is_none(),
        "{:?}",
        w.players[0].log
    );
    assert_eq!(deliveries(&w).len(), peak + 1);
}
