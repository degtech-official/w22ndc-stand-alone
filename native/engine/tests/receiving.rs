use w22_core::{
    deposits::Pile,
    protocol::{
        catalog::{Item, Part::*, STARTER},
        math::*,
        orders::{Op, Order},
        state::{Freight, Trailer, Unit, Wait, Zone},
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

#[test]
fn the_opponent_sees_a_moving_grip_but_neither_the_cargo_nor_hidden_pickups() {
    let mut w = World::new(482731, 2).unwrap();
    let worker = w.units[0].body;
    let pile = 9911;
    let cargo = 98981321;
    w.piles.push(Pile::new(
        pile,
        worker.at.offset(0, -4000),
        "Укрытие",
        Zone::Local,
        Pos::default(),
        0,
        vec![Item::new(Cpu, cargo)],
    ));
    let remote = w.players[1].center.at;
    let nearby = worker.at.offset(12000, 0);
    w.players[1].center.at = nearby;
    w.observe();
    w.submit(0, &Order::new(Op::Collect).one(worker.id).target(pile))
        .unwrap();
    let contact = |w: &World| {
        w.projection(1, false)
            .contacts
            .into_iter()
            .find(|c| c.body.id == worker.id)
            .unwrap()
    };
    let mut reaches = std::collections::BTreeSet::new();
    let mut pickup = None;
    for _ in 0..110 {
        steps(&mut w, BATCH);
        let c = contact(&w);
        assert!(c.visible);
        let Some(pose) = c.loading else {
            continue;
        };
        let raw = serde_json::to_string(&c).unwrap();
        assert!(!raw.contains(&cargo.to_string()) && !raw.contains("queue") && !raw.contains("cargo"));
        if pose.reach > 0 {
            reaches.insert(pose.reach);
        }
        if let Some(tick) = pose.lifted {
            assert!(pose.open && tick <= w.tick);
            assert_eq!(w.unit(worker.id).unwrap().cargo[0].id, cargo);
            pickup = Some(tick);
            break;
        }
    }
    assert!(reaches.len() >= 2, "{reaches:?}");
    assert!(pickup.is_some(), "no observed lift");
    w.players[1].center.at = remote;
    steps(&mut w, BATCH);
    let stale = contact(&w);
    assert!(!stale.visible && stale.loading.is_none());
    w.players[1].center.at = nearby;
    steps(&mut w, BATCH);
    let visible = contact(&w);
    assert!(visible.visible && visible.loading.is_some_and(|p| p.open && p.lifted.is_none()));
    w.players[1].eliminated = true;
    assert!(contact(&w).loading.is_none());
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
        let r = &w.players[0].reception;
        all.extend(r.parked.iter().map(|w| w.item.id));
        all.extend(r.flights.iter().flat_map(|f| serials(&f.items)));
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
        checkpoints.last(),
        Some(&vec![91, 92, 93, 94]),
        "turns={turns} {:?}",
        w.players[0].log
    );
    assert_eq!(lifts.len(), 3);
    assert_eq!(lifts.iter().map(|e| e.2).sum::<i64>(), 4);
    assert!(lifts.iter().all(|e| e.1 == id));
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
#[test]
fn two_collectors_can_lift_different_serials_on_the_same_face() {
    shared_pile(vec![Item::new(Cpu, 90001), Item::new(Cell, 90002)]);
    shared_pile(vec![Item::new(Cpu, 90001)]);
}

fn shared_pile(items: Vec<Item>) {
    let expected: Vec<_> = items.iter().map(|k| k.id).collect();
    let mut w = World::new(482731, 2).unwrap();
    let at = w.units[0].body.at.offset(0, -4000);
    let id = 9900;
    w.piles.push(Pile::new(
        id,
        at,
        "Общий груз",
        Zone::Local,
        Pos::default(),
        0,
        items,
    ));
    let first = w.units[0].body.id;
    let kit = w.players[0].allocate(STARTER);
    let other = w.players[0]
        .create_unit(kit, at.offset(4000, 0), 0, "Второй")
        .unwrap();
    let second = other.body.id;
    w.units.insert(2, other);
    w.observe();
    w.submit(0, &Order::new(Op::Collect).group(vec![first, second]).target(id))
        .unwrap();
    let mut overlap = false;
    for _ in 0..400 {
        w.step();
        let picks = [first, second].map(|i| {
            w.unit(i)
                .unwrap()
                .queue
                .iter()
                .find(|t| t.pick != 0 && t.left > 0)
                .map(|t| t.pick)
        });
        if let [Some(a), Some(b)] = picks {
            assert_ne!(a, b);
            overlap = true;
        }
        if w.piles.last().unwrap().items().is_empty() {
            break;
        }
    }
    assert_eq!(overlap, expected.len() == 2);
    let mut ids = Vec::new();
    for i in [first, second] {
        let cargo = &w.unit(i).unwrap().cargo;
        assert!(cargo.len() <= 1);
        ids.extend(cargo.iter().map(|k| k.id));
    }
    ids.sort_unstable();
    assert_eq!(ids, expected);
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
fn the_bed_of_a_second_vehicle_takes_precedence_over_the_first_train() {
    let (mut w, first, second) = two_collectors();
    w.submit(0, &Order::new(Op::Deliver).group(vec![first, second]))
        .unwrap();
    w.step();
    let service = &w.players[0].reception;
    assert_eq!(service.visitors.len(), 2);
    assert_eq!(service.parked.len(), 2);
    assert_eq!(service.flights.len(), 2);
    assert!(
        service
            .flights
            .iter()
            .all(|f| f.kind == Freight::Tray && !f.carrying())
    );
    assert_eq!(w.unit(first).unwrap().train().count(), 0);
    assert!(deliveries(&w).is_empty());
    assert!(w.view(1).reception.parked.is_empty());
    assert!(w.view(1).reception.flights.is_empty());
    let first_pick = service
        .flights
        .iter()
        .find(|f| f.owner.source == first)
        .unwrap()
        .pickup;
    let first_arrival = service.flights.iter().map(|f| f.arrival).min().unwrap();
    steps(&mut w, first_pick - 1);
    let freed = w.unit(first).unwrap();
    assert!(freed.cargo.is_empty() && freed.program.is_none());
    assert!(
        w.players[0]
            .reception
            .flights
            .iter()
            .any(|f| f.owner.source == first && f.items[0].id == 93)
    );
    assert!(w.players[0].warehouse.is_empty());
    w.submit(0, &Order::new(Op::Stop).one(first)).unwrap();
    let delay = first_arrival - w.tick;
    steps(&mut w, delay - 1);
    assert!(deliveries(&w).is_empty());
    w.step();
    assert_eq!(deliveries(&w)[0].0, first_arrival);
    assert!(
        w.players[0]
            .reception
            .flights
            .iter()
            .any(|f| f.kind == Freight::Cart && f.cart_id == 92)
    );
    steps(&mut w, 540);
    let p = &w.players[0];
    assert_eq!(
        p.warehouse.iter().map(|k| k.id).collect::<Vec<_>>(),
        [91, 92, 93, 94]
    );
    assert_eq!((p.stats.gathered, p.stats.cycles), (4, 2));
    assert_eq!(p.reception.free(&p.shop), 2);
}

#[test]
fn losing_power_or_cancelling_before_pickup_never_transfers_the_bed() {
    let (mut w, first, second) = two_collectors();
    w.submit(0, &Order::new(Op::Deliver).group(vec![first, second]))
        .unwrap();
    steps(&mut w, 10);
    w22_core::power::drain(&mut w.units[0], i64::MAX);
    w.submit(0, &Order::new(Op::Stop).one(second)).unwrap();
    w.step();
    assert_eq!(w.unit(first).unwrap().queue[0].wait, Wait::Power);
    assert!(
        w.players[0]
            .reception
            .flights
            .iter()
            .all(|f| f.kind == Freight::Cart)
    );
    assert_eq!(w.unit(second).unwrap().cargo[0].id, 94);
    steps(&mut w, 760);
    assert_eq!(
        w.players[0].warehouse.iter().map(|k| k.id).collect::<Vec<_>>(),
        [91, 92, 93]
    );
    assert_eq!(w.players[0].stats.cycles, 1);
}

#[test]
fn no_empty_bed_round_trip_and_raw_is_not_available_while_airborne() {
    let mut w = depot();
    let u = &mut w.units[0];
    hitch(u, 91);
    let id = u.body.id;
    u.systems.metal = 156;
    w.submit(0, &Order::new(Op::Return).one(id)).unwrap();
    w.step();
    assert!(w.unit(id).unwrap().body.trailer.is_none());
    assert!(w.unit(id).unwrap().program.is_none());
    assert_eq!(w.players[0].reception.parked.len(), 1);
    assert!(deliveries(&w).is_empty());
    w.submit(0, &Order::new(Op::UnloadRaw).one(id)).unwrap();
    w.step();
    let f = w.players[0]
        .reception
        .flights
        .iter()
        .find(|f| f.kind == Freight::Raw)
        .unwrap();
    let (pickup, arrival) = (f.pickup, f.arrival);
    steps(&mut w, pickup - 3);
    assert_eq!(w.unit(id).unwrap().systems.metal, 156);
    w.step();
    assert_eq!(w.unit(id).unwrap().systems.metal, 0);
    assert_eq!(w.players[0].metal, 0);
    steps(&mut w, arrival - pickup - 1);
    assert_eq!(w.players[0].metal, 0);
    w.step();
    assert_eq!(w.players[0].metal, 156);
}

#[test]
fn field_detach_creates_distinct_collectible_singletons_and_keeps_cargo() {
    let mut w = depot();
    let u = &mut w.units[0];
    u.body.at = u.body.at.offset(0, -25000);
    hitch(u, 91);
    hitch(u, 92);
    u.cargo.push(Item::new(Cpu, 93));
    let carts = u.train().collect::<Vec<_>>();
    let id = u.body.id;
    let before = w.piles.len();
    let order = Order::new(Op::DetachTrain).one(id);
    w.submit(0, &order).unwrap();
    w.step();
    w.observe();
    let v = w.view(0);
    assert!(w.submit(0, &order).is_err());
    let driver = w.unit(id).unwrap();
    assert_eq!(driver.cargo.len(), 1);
    assert_eq!(driver.cargo[0].id, 93);
    assert!(driver.train().next().is_none());
    assert_eq!(w.piles.len(), before + 2);
    for (n, p) in w.piles[before..].iter().enumerate() {
        assert_eq!(p.cart, Some(carts[n]));
        assert_eq!(p.items().len(), 1);
        assert_eq!(p.items()[0].id, 91 + n as i64);
        assert!(!p.items()[0].tow);
        let visible = v.site(p.id).expect("cart seen in range");
        assert_eq!(visible.cart, p.cart);
        assert!(!visible.dual);
    }
    assert!(v.reception.flights.is_empty());
    let pile = w.piles[before].id;
    w.submit(
        0,
        &Order {
            repeat: Some(false),
            ..Order::new(Op::Collect).one(id).target(pile)
        },
    )
    .unwrap();
    for _ in 0..1800 {
        w.step();
        if w.piles[before].items().is_empty() {
            break;
        }
    }
    assert!(w.piles[before].items().is_empty());
    assert!(w.view(0).site(pile).unwrap().cart.is_none());
    assert_eq!(w.piles[before + 1].items()[0].id, 92);
}

#[test]
fn range_is_inclusive_and_outlying_wagons_remain_real_one_item_piles() {
    let mut w = depot();
    let line = w.players[0].shop.lanes[0].at;
    let u = &mut w.units[0];
    hitch(u, 91);
    hitch(u, 92);
    u.body.trailer.as_mut().unwrap().at = line.offset(0, -40_000);
    u.wagons[0].at = line.offset(0, -40_001);
    let id = u.body.id;
    let count = w.piles.len();
    w.submit(0, &Order::new(Op::Deliver).one(id)).unwrap();
    w.step();
    assert_eq!(w.players[0].reception.parked.len(), 1);
    assert_eq!(w.piles.len(), count + 1);
    assert_eq!(w.piles[count].items()[0].id, 92);
    steps(&mut w, 600);
    assert_eq!(w.players[0].warehouse.len(), 1);
    assert_eq!(w.players[0].warehouse[0].id, 91);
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
    assert!(!w.players[0].reception.flights.is_empty());
    steps(&mut w, 1400);
    assert_eq!(deliveries(&w).len(), peak + 1);
}

fn train(u: &mut Unit, first: Id, n: usize) {
    let b = u.body;
    let mut pivot = offset_at(b.at, b.heading, -b.radius);
    for j in 0..n {
        let kind = if j % 2 == 0 { HullS } else { HullXs };
        let half = Trailer::shape(kind).0;
        let t = Trailer {
            kind,
            at: offset_at(pivot, b.heading, -half - 1150),
            heading: b.heading,
        };
        if u.body.trailer.is_some() {
            u.wagons.push(t);
        } else {
            u.body.trailer = Some(t)
        }
        u.cargo.push(Item {
            tow: true,
            ..Item::new(kind, first + j as Id)
        });
        pivot = offset_at(t.at, b.heading, -half);
    }
    check_links(u);
}
#[test]
fn manual_reversal_with_five_carts_keeps_the_hitches_and_clears_the_tail() {
    let mut w = depot();
    let u = &mut w.units[0];
    u.body.at = u.body.at.offset(0, -23500);
    u.body.heading = 0;
    train(u, 101, 5);
    let id = u.body.id;
    let goal = offset_at(u.body.at, u.body.heading, -16500);
    w.observe();
    w.submit(0, &Order::new(Op::Move).one(id).at(goal)).unwrap();
    for _ in 0..60 * HZ {
        w.step();
        let mover = w.unit(id).unwrap();
        check_links(mover);
        assert_eq!(mover.train().count(), 5);
        if mover.body.at.dist(goal) < 550 {
            return;
        }
    }
    let mover = w.unit(id).unwrap();
    panic!(
        "failed to turn at {:?} toward {goal:?} {:?}",
        mover.body.at, mover.blocked
    );
}

#[test]
fn eleven_carts_do_not_the_driver_and_blocked_arrivals_resume() {
    let mut w = depot();
    let a = w.units[0].body.id;
    train(&mut w.units[0], 91, 11);
    w.units[0].cargo.push(Item::new(Cpu, 110));
    let lane = w.players[0].shop.lanes[0].at;
    let mut ids = vec![a];
    for (x, y, item) in [(-6100, -9500, 115), (-11200, -9520, 116)] {
        let p = &mut w.players[0];
        let parts = p.allocate(STARTER);
        let mut u = p.create_unit(parts, lane.offset(x, y), 9000, "Доставка").unwrap();
        assert!(p.near(&u));
        if item == 115 {
            train(&mut u, item, 1);
        } else {
            u.cargo.push(Item::new(Cell, item));
        }
        ids.push(u.body.id);
        w.units.push(u);
    }
    w.units.sort_by_key(|u| u.body.id);
    let b = ids[1];
    let c = ids[2];
    w.submit(0, &Order::new(Op::Deliver).group(ids.clone())).unwrap();
    w.step();
    let v = w.view(0);
    assert_eq!(v.reception.free(&v.shop), 0);
    assert_eq!(v.reception.parked.len(), 12);
    assert_eq!(v.reception.flights.len(), 2);
    assert!(v.unit(b).unwrap().program.is_none());
    assert_eq!(v.unit(c).unwrap().queue[0].wait, Wait::Berth);
    let reach = v
        .reception
        .parked
        .iter()
        .map(|w| w.cart.at.dist(lane))
        .max()
        .unwrap();
    let flight = v
        .reception
        .flights
        .iter()
        .find(|f| f.kind == Freight::Tray)
        .unwrap();
    let first = flight.pickup;
    steps(&mut w, first - 1);
    assert_eq!(w.tick, first);
    assert!(w.unit(a).unwrap().program.is_none());
    assert!(w.players[0].reception.parked.len() >= 10);
    let mut arrived = 0;
    for _ in 0..2700 {
        w.step();
        let p = &w.players[0];
        assert!(p.reception.flights.len() <= 2);
        if p.warehouse.len() == 14 {
            arrived = w.tick;
            break;
        }
    }
    assert!(arrived > first, "{:?}", w.players[0].log);
    let p = &w.players[0];
    assert_eq!((p.stats.gathered, p.stats.cycles), (14, 3));
    assert!(p.reception.parked.is_empty() && p.reception.flights.is_empty());
    assert!(ids.iter().all(|&id| w.unit(id).unwrap().trips == 1));
    eprintln!(
        "11 carts and a tray + 2 more drivers. Last cart {reach} mm, release {first}, all stocked {arrived} ticks"
    );
}

#[test]
fn all_five_lines_have_two_distinct_active_carriers_and_deterministic_restores() {
    use w22_core::protocol::{state::Line, terrain::Workshop};
    for side in 0..4 {
        let mut w = World::new(482731, 4).unwrap();
        let p = &mut w.players[side];
        p.shop = Workshop::new(side, 5);
        p.lines.resize(5, Line::default());
        let u = w.units.iter_mut().find(|u| u.body.side == side).unwrap();
        u.body.at = p.shop.receiving();
        u.body.heading = if p.shop.sy == 1 { 9000 } else { 27000 };
        let id = u.body.id;
        train(u, 101, 11);
        w.submit(side, &Order::new(Op::Deliver).one(id)).unwrap();
        w.step();
        let v = w.view(side);
        assert_eq!(v.reception.parked.len(), 11);
        assert_eq!(v.reception.flights.len(), 10);
        for pair in v.reception.flights.windows(2) {
            assert!(pair[0].pickup + 18 <= pair[1].pickup);
        }
        let get = |i: usize| v.reception.flights.iter().find(|f| f.carrier == i).unwrap();
        for i in 0..10 {
            assert!(get(i).arrival > get(i).pickup && get(i).pickup > 1);
            for j in 0..i {
                assert_ne!(get(i).pad, get(j).pad);
                assert_ne!(get(i).cart_id, get(j).cart_id);
            }
        }
        let mut checkpoint = w.clone();
        steps(&mut w, 820);
        steps(&mut checkpoint, 820);
        assert_eq!(w.digest(), checkpoint.digest());
        assert_eq!(w.players[side].stats.gathered, 11);
    }
}
