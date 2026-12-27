use std::collections::BTreeSet;
use w22_core::{
    protocol::{
        catalog::{Item, Part::*},
        math::*,
        orders::{Op, Order},
        state::{Commander, Crew, Stage, View},
    },
    world::World,
};
use w22_orders::harvest::Harvest;

fn orders(h: &mut Harvest, v: &View) -> Vec<Order> {
    h.step(v, &BTreeSet::new(), |_| true)
}

#[test]
fn ammunition_arm_waits_for_a_command_but_collectors_and_explicit_toggles_still_work() {
    let mut w = World::new(482731, 2).unwrap();
    let mut v = w.view(0);
    let at = v.units[0].body.at;
    let mut h = Harvest::default();
    assert!(h.enabled(&v.units[0]));
    let kit = w22_core::protocol::catalog::defaults().remove(3);
    let stock = w.players[0].allocate(&kit.parts);
    let gun = w.players[0].create_unit(stock, at, 0, "M").unwrap();
    let id = gun.body.id;
    assert!(!h.enabled(&gun));
    v.units = vec![gun];
    v.piles.truncate(1);
    let pile = &mut v.piles[0];
    pile.empty = false;
    pile.visible = true;
    pile.seen = v.tick;
    pile.top = Some(Item::new(Cpu, 901));
    pile.items.clear();
    assert!(orders(&mut h, &v).is_empty());
    assert!(!h.enabled(&v.units[0]));
    h.toggle(&[id], true);
    assert!(h.enabled(&v.units[0]));
    let trip = orders(&mut h, &v);
    assert_eq!(trip.len(), 1);
    assert_eq!(trip[0].units, [id]);
    assert!(trip[0].assisted);
    h.toggle(&[id], false);
    assert!(!h.enabled(&v.units[0]));
}

#[test]
fn nearest_disclosed_compatible_load_has_a_stable_tie_break() {
    let mut v = World::new(482731, 2).unwrap().view(0);
    v.tick = 4 * BATCH;
    v.units.retain(|u| u.component(Manipulator));
    let center = v.center.at;
    let id = v.units[0].body.id;
    v.units[0].body.at = center;
    let pile = |n, d, part| {
        let mut p = v.piles[0].clone();
        p.id = n;
        p.at = center.offset(d, 0);
        p.empty = false;
        p.visible = true;
        p.seen = v.tick;
        p.dual = false;
        p.top = Some(Item::new(part, n * 10));
        p.items.clear();
        p.more = false;
        p
    };
    let mut rows = vec![
        pile(9, 15000, Cpu),
        pile(5, 15000, Cpu),
        pile(7, 9000, Jet),
        pile(1, 1000, Cpu),
        pile(2, 2000, Cpu),
        pile(3, 3000, Cpu),
        pile(4, 45000, Cpu),
    ];
    rows[3].seen -= BATCH;
    rows[4].empty = true;
    rows[5].top.as_mut().unwrap().grams = i64::MAX;
    rows[6].visible = false;
    v.piles = rows;
    let pick = |v: &View| orders(&mut Harvest::default(), v).first().map(|o| o.target);
    assert_eq!(pick(&v), Some(7));
    v.units[0].filter = vec![Cpu];
    assert_eq!(pick(&v), Some(5));
    v.piles.reverse();
    assert_eq!(pick(&v), Some(5));
    let site = v.piles.iter_mut().find(|p| p.id == 7).unwrap();
    site.items = vec![site.top.unwrap(), Item::new(Cpu, 901)];
    assert_eq!(pick(&v), Some(7));
    v.units[0]
        .parts
        .iter_mut()
        .find(|p| p.kind == Manipulator)
        .unwrap()
        .condition = 0;
    assert_eq!(pick(&v), Some(5));
    v.piles.retain(|p| p.id < 5);
    assert_eq!(pick(&v), None);
    v.piles.iter_mut().find(|p| p.id == 4).unwrap().visible = true;
    assert_eq!(pick(&v), Some(4));
    v.piles.iter_mut().find(|p| p.id == 4).unwrap().visible = false;
    assert_eq!(pick(&v), None);
    assert!(Harvest::default().enabled(v.unit(id).unwrap()));
}

#[test]
fn fresh_gripper_information_outside_locator_coverage_is_not_a_new_destination() {
    let mut w = World::new(482731, 2).unwrap();
    let v = w.view(0);
    let at = v.center.at.offset(42_000, 0);
    let trip = orders(&mut Harvest::default(), &v).remove(0);
    let destination = trip.target;
    // Only the selected pile is in this fixture. Drop the old sample from
    // the original location so the gripper reports the new coordinates.
    w.piles.retain(|p| p.id == destination);
    w.players[0].survey.clear();
    let pile = w.piles.iter_mut().find(|p| p.id == destination).unwrap();
    pile.at = at.offset(3_000, 0);
    for u in w.units.iter_mut().filter(|u| u.body.side == 0) {
        u.body.at = at;
        for sensor in u.parts.iter_mut().filter(|p| p.kind == Locator) {
            sensor.condition = 0;
        }
    }
    w.tick = BATCH;
    w.observe();
    let v = w.view(0);
    let info = v.site(destination).unwrap();
    assert_eq!(info.seen, w.tick, "the gripper still knows this pile");
    assert_eq!(info.at, at.offset(3000, 0));
    assert!(!info.visible);
    assert!(orders(&mut Harvest::default(), &v).is_empty());
    assert_eq!(w.submit(0, &trip), Err("PILE"));
    let scout = w
        .units
        .iter_mut()
        .find(|u| u.body.id == v.units[1].body.id)
        .unwrap();
    scout
        .parts
        .iter_mut()
        .find(|p| p.kind == Locator)
        .unwrap()
        .condition = 100;
    w.observe();
    let revealed = w.view(0);
    assert!(revealed.site(destination).unwrap().visible);
    assert_eq!(
        orders(&mut Harvest::default(), &revealed).first().unwrap().target,
        destination
    );
    assert_eq!(w.submit(0, &trip), Ok(()));
}

#[test]
fn handover_distinguishes_an_assisted_trip_from_a_manual_one_to_the_same_pile() {
    let mut w = World::new(482731, 2).unwrap();
    let v = w.view(0);
    let id = v.units[0].body.id;
    let assisted = orders(&mut Harvest::default(), &v).remove(0);
    assert!(assisted.assisted);
    assert_eq!(w.advance(&[vec![assisted.clone()], vec![]])[0], ["OK"]);
    let mut successor = Harvest::default();
    successor.toggle(&[id], false);
    assert_eq!(orders(&mut successor, &w.view(0)).len(), 1);
    let manual = Order {
        assisted: false,
        ..assisted.clone()
    };
    assert_eq!(w.submit(0, &manual), Ok(()));
    assert_eq!(w.submit(0, &assisted), Err("BUSY"));
    let mut successor = Harvest::default();
    successor.toggle(&[id], false);
    assert!(orders(&mut successor, &w.view(0)).is_empty());
    assert!(!w.view(0).unit(id).unwrap().program.unwrap().assisted);
    let forged = Order {
        assisted: true,
        ..Order::new(Op::Move).one(id).at(v.center.at)
    };
    assert!(forged.check().is_err());
}

#[test]
fn manual_orders_and_passive_participants_do_not_start_or_cancel_jobs() {
    let mut w = World::new(482731, 2).unwrap();
    let mut v = w.view(0);
    let mut h = Harvest::default();
    let id = v.units[0].body.id;
    let mut muted = h.step(&v, &BTreeSet::from([id]), |_| true);
    assert!(muted.is_empty());
    assert!(
        Harvest::default()
            .step(&v, &BTreeSet::new(), |_| false)
            .is_empty()
    );
    v.crew = Some(Crew {
        seat: 1,
        observer: true,
        commanders: vec![],
        orders: vec![],
        vote_seconds: 0,
    });
    muted = orders(&mut Harvest::default(), &v);
    assert!(muted.is_empty());
    let mut h = Harvest::default();
    v.crew = None;
    h.toggle(&[id], false);
    assert!(orders(&mut h, &v).is_empty());
    h.toggle(&[id], true);
    let batch = orders(&mut h, &v);
    assert_eq!(batch.len(), 1);
    let manual = Order::new(Op::Collect).one(id).target(batch[0].target);
    h.manual(&manual, v.tick);
    assert_eq!(w.advance(&[vec![manual], vec![]])[0], ["OK"]);
    h.toggle(&[id], false);
    assert!(orders(&mut h, &w.view(0)).is_empty());
    assert!(w.view(0).unit(id).unwrap().program.unwrap().repeat);
}

#[test]
fn disabling_only_interrupts_an_assisted_outbound_trip() {
    let mut w = World::new(482731, 2).unwrap();
    let mut h = Harvest::default();
    let v = w.view(0);
    let id = v.units[0].body.id;
    let batch = orders(&mut h, &v);
    assert_eq!(batch.len(), 1);
    assert_eq!(w.advance(&[batch, vec![]])[0], ["OK"]);
    let v = w.view(0);
    assert!(!v.unit(id).unwrap().program.unwrap().repeat);
    h.toggle(&[id], false);
    let cancel = orders(&mut h, &v);
    assert_eq!(cancel.len(), 1);
    assert!(matches!(cancel[0].op, Op::Cancel | Op::Hold));
    assert_eq!(w.advance(&[cancel, vec![]])[0], ["OK"]);
    let v = w.view(0);
    assert!(v.unit(id).unwrap().program.is_none());
    assert!(orders(&mut h, &v).is_empty());
    h.toggle(&[id], true);
    assert_eq!(orders(&mut h, &v).len(), 1);
}

#[test]
fn one_suggestion_for_a_shared_machine_and_a_new_sender_after_departure() {
    let mut v = World::new(482731, 2).unwrap().view(0);
    let id = v.units[0].body.id;
    let team = [0, 2, 6].map(|seat| Commander {
        seat,
        name: format!("Player {seat}"),
        agrees: false,
        reconnect_seconds: None,
    });
    let mut sent = vec![];
    for person in &team {
        v.crew = Some(Crew {
            seat: person.seat,
            observer: false,
            commanders: team.to_vec(),
            orders: vec![],
            vote_seconds: 0,
        });
        let mut h = Harvest::default();
        for order in orders(&mut h, &v) {
            assert_eq!(order.units, [id]);
            sent.push(person.seat);
        }
        h.toggle(&[id], false);
        assert!(orders(&mut h, &v).is_empty());
    }
    assert_eq!(sent.len(), 1);
    let crew = v.crew.as_mut().unwrap();
    crew.commanders.retain(|p| p.seat != sent[0]);
    let mut total = 0;
    for member in team.iter().filter(|p| p.seat != sent[0]) {
        v.crew.as_mut().unwrap().seat = member.seat;
        total += orders(&mut Harvest::default(), &v).len();
    }
    assert_eq!(total, 1);
}

#[test]
fn four_corners_finish_deliveries_and_start_a_new_trip_without_clicks() {
    let mut w = World::new(482731, 4).unwrap();
    let mut planners: [_; 4] = std::array::from_fn(|_| Harvest::default());
    let mut delivered = [None; 4];
    let mut next = [false; 4];
    let mut targets: [Vec<Id>; 4] = std::array::from_fn(|_| Vec::new());
    for _ in 0..(180 * HZ / BATCH) {
        let mut commands = Vec::new();
        for side in 0..4 {
            let v = w.projection(side, false);
            let batch = orders(&mut planners[side], &v);
            assert!(batch.len() <= 1);
            let truck = &v.units[0];
            if truck.trips > 0 && v.stats.gathered > 0 {
                delivered[side].get_or_insert(v.tick);
            }
            if truck.trips > 0 && truck.program.is_some_and(|p| p.stage == Stage::Out) {
                next[side] = true;
            }
            for o in &batch {
                assert_eq!(o.op, Op::Collect);
                assert_eq!(o.repeat, Some(false));
                assert_eq!(o.units, [truck.body.id]);
                assert_eq!(v.site(o.target).unwrap().seen, v.tick);
                targets[side].push(o.target);
            }
            commands.push(batch);
        }
        let receipts = w.advance(&commands);
        assert!(receipts.iter().flatten().all(|c| c == "OK"));
        if next.iter().all(|&b| b) && delivered.iter().all(Option::is_some) {
            break;
        }
    }
    eprintln!("delivery ticks {delivered:?}, sites {targets:?}, second trips {next:?}");
    assert!(delivered.iter().all(Option::is_some) && next.iter().all(|&b| b));
}
