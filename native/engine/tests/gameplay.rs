use w22_core::{
    actions::schedule,
    protocol::{catalog::*, math::*, orders::*},
    space::legal,
    world::World,
};

fn stock(w: &mut World, parts: &[Part]) -> Vec<Id> {
    let p = &mut w.players[0];
    let items = p.allocate(parts);
    let ids = items.iter().map(|p| p.id).collect();
    p.warehouse.extend(items);
    ids
}
fn steps(w: &mut World, n: i64) {
    for _ in 0..n {
        w.tick += 1;
        w.produce()
    }
}
#[test]
fn starting_army_and_known_information() {
    for count in 2..=4 {
        let w = World::new(482731, count).unwrap();
        for side in 0..count {
            let s = w.view(side);
            assert_eq!(s.center.hp, 1920);
            assert_eq!(s.lines.len(), 1);
            assert_eq!(s.units.len(), 2);
            assert_eq!(s.units[0].hull, Hull::M);
            assert_eq!(
                s.units[0]
                    .parts
                    .iter()
                    .filter(|p| p.kind == Part::Manipulator)
                    .count(),
                2
            );
            assert!(s.units[1].body.air && s.units[1].component(Part::Locator));
            assert_eq!(s.units[1].hull, Hull::XS);
            assert!(s.units.iter().all(|u| u.body.side == side));
            assert!(s.contacts.is_empty() && s.shops.is_empty());
            assert!(s.piles.iter().all(|p| p.items.is_empty()));
            assert!(s.grid.contains(&2) && s.grid.contains(&0));
        }
    }
}

#[test]
fn reusing_a_serial_fails_as_a_whole_and_cancellation_releases_the_reservation() {
    let mut w = World::new(12, 2).unwrap();
    let b = &defaults()[0];
    let ids = stock(&mut w, &b.parts);
    let build = Order::build(ids.clone(), b.name.clone());
    w.submit(0, &build).unwrap();
    assert!(w.players[0].warehouse.is_empty());
    let other = stock(&mut w, &b.parts);
    let mut combo = other.clone();
    combo[0] = ids[0];
    assert_eq!(w.submit(0, &Order::build(combo, b.name.clone())), Err("RESERVED"));
    assert_eq!(w.players[0].warehouse.len(), other.len());
    steps(&mut w, 320);
    w.submit(
        0,
        &Order {
            job: 1,
            ..Order::new(Op::CancelJob)
        },
    )
    .unwrap();
    assert_eq!(w.players[0].warehouse.len(), other.len() + ids.len());
    assert_eq!(w.players[0].stats.built, 0);
    w.submit(0, &build).unwrap();
    steps(&mut w, 600);
    assert_eq!(w.players[0].stats.built, 1);
}

#[test]
fn expanding_to_five_lines_keeps_yard_blocked_and_only_stalls_the_occupied_exit() {
    let mut w = World::new(8828, 2).unwrap();
    let yard = w.players[0].shop.yard;
    assert!(!legal(yard.at, 200, &w.field.blocks));
    for part in UPGRADE {
        stock(&mut w, &[part]);
        w.players[0].install(w.tick);
    }
    assert_eq!(w.players[0].tier, 2);
    for _ in 1..5 {
        stock(&mut w, EXTEND);
        w.submit(0, &Order::new(Op::Expand)).unwrap();
        steps(&mut w, 24 * HZ);
        assert_eq!(w.players[0].shop.yard, yard);
    }
    assert_eq!(w.players[0].shop.hall, yard);
    assert_eq!(w.submit(0, &Order::new(Op::Expand)), Err("LANES"));
    let tank = &defaults()[4];
    for _ in 0..5 {
        let ids = stock(&mut w, &tank.parts);
        w.submit(0, &Order::build(ids, tank.name.clone())).unwrap();
    }
    let old = w.units[0].body.at;
    w.units[0].body.at = w.players[0].shop.gate_for(2, Hull::L);
    steps(&mut w, 60 * HZ);
    assert_eq!(w.players[0].stats.built, 4);
    assert!(w.players[0].lines[2].job.as_ref().unwrap().blocked);
    for (i, u) in w
        .units
        .iter()
        .filter(|u| u.body.side == 0 && u.hull == Hull::L)
        .enumerate()
    {
        let lane = [0, 1, 3, 4][i];
        let site = &w.players[0].shop;
        assert_eq!(u.body.at, site.gate_for(lane, Hull::L));
        assert_eq!(u.body.heading, site.outbound());
        assert_eq!(u.queue[0].to.unwrap().x, u.body.at.x);
        assert!(u.queue[0].to.unwrap().y.abs() < u.body.at.y.abs());
    }
    w.units[0].body.at = old;
    steps(&mut w, w22_core::protocol::terrain::TRANSFER_TICKS + 6);
    assert_eq!(w.players[0].stats.built, 5);
    assert_eq!(
        w.units
            .iter()
            .find(|u| u.body.id == w.players[0].machine)
            .unwrap()
            .body
            .at,
        w.players[0].shop.gate_for(2, Hull::L)
    );
}

#[test]
fn recycler_is_separate_and_recovers_resources_with_losses() {
    let mut w = World::new(991, 2).unwrap();
    let id = stock(&mut w, &[Part::HullM])[0];
    let c = Order {
        item: id,
        ..Order::new(Op::Scrap)
    };
    assert_eq!(w.submit(0, &c), Err("RECYCLER"));
    stock(&mut w, RECYCLER);
    w.submit(0, &Order::new(Op::InstallRecycler)).unwrap();
    steps(&mut w, 18 * HZ);
    let before = (w.players[0].metal, w.players[0].electronics);
    w.submit(0, &c).unwrap();
    steps(&mut w, 1);
    assert!(w.players[0].lines[0].job.is_none());
    assert!(w.players[0].recycler.as_ref().unwrap().job.is_some());
    steps(&mut w, Part::HullM.spec().cut);
    let part = Part::HullM.spec();
    assert_eq!(w.players[0].metal - before.0, part.metal * 75 / 100);
    assert_eq!(w.players[0].electronics - before.1, part.electronics * 65 / 100);
}

#[test]
fn shared_recycling_uses_free_stock_after_manual_work_and_cancels_once() {
    use Part::*;
    let mut w = World::new(73, 2).unwrap();
    let ids = stock(&mut w, &[Cpu, Cpu, Wave, Locator, Cell]);
    for (item, condition) in w.players[0].warehouse.iter_mut().zip([51, 50, 49, 20, 90]) {
        item.condition = condition;
    }
    let policy = Order {
        threshold: Some(51),
        exclude: Some(vec![Locator]),
        ..Order::new(Op::AutoScrap).toggle(true)
    };
    let encoded = serde_json::to_string(&policy).unwrap();
    assert!(encoded.contains("autoScrap"));
    let decoded: Order = serde_json::from_str(&encoded).unwrap();
    assert!(!w.view(0).auto_scrap.on);
    w.submit(0, &decoded).unwrap();
    steps(&mut w, HZ);
    assert_eq!(w.view(0).warehouse.len(), 5);
    assert!(!w.view(1).auto_scrap.on);
    w.players[0].recycler = Some(Default::default());
    let manual = Order {
        item: ids[4],
        ..Order::new(Op::Scrap)
    };
    w.submit(0, &manual).unwrap();
    steps(&mut w, BATCH);
    let j = w.players[0].jobs().next().unwrap();
    assert!(!j.automatic && j.items[0].id == ids[4]);
    assert_eq!(w.players[0].jobs().count(), 1);
    steps(&mut w, Cell.spec().cut);
    let j = w.players[0].jobs().next().unwrap();
    assert!(j.automatic && j.items[0].id == ids[2]);
    assert_eq!(
        w.submit(
            0,
            &Order {
                item: ids[2],
                ..Order::new(Op::Scrap)
            }
        ),
        Err("RESERVED")
    );
    w.submit(0, &Order::new(Op::AutoScrap).toggle(false)).unwrap();
    steps(&mut w, HZ * 2);
    assert_eq!(w.players[0].warehouse.len(), 3);
    assert_eq!(w.players[0].jobs().count(), 0);
    w.submit(0, &Order::new(Op::AutoScrap).toggle(true)).unwrap();
    steps(&mut w, BATCH);
    let job = w.players[0].jobs().next().unwrap();
    assert_eq!(job.items[0].id, ids[1]);
    let cancel = Order {
        job: job.id,
        ..Order::new(Op::CancelJob)
    };
    w.submit(0, &cancel).unwrap();
    steps(&mut w, HZ * 2);
    assert_eq!(w.view(0).warehouse.len(), 3);
    assert!(!w.view(0).auto_scrap.on);
    assert_eq!(w.view(0).auto_scrap.exclude, vec![Locator]);
    assert_eq!(
        w.submit(
            0,
            &Order {
                threshold: Some(0),
                ..policy.clone()
            }
        ),
        Err("INTENT")
    );
    assert_eq!(
        w.submit(
            0,
            &Order {
                exclude: Some(vec![Cpu, Cpu]),
                ..policy
            }
        ),
        Err("INTENT")
    );
    assert_eq!(w.view(0).auto_scrap.threshold, 51);
}

#[test]
fn movement_locator_and_magazine_run_together_and_second_leg_waits() {
    let mut w = World::new(123456, 2).unwrap();
    let b = &defaults()[2];
    let items = w.players[0].allocate(&b.parts);
    let u = w.players[0].create_unit(items, pt(13000, 0), 0, &b.name).unwrap();
    let id = u.body.id;
    w.units.insert(2, u);
    for c in [
        Order::new(Op::Move).one(id).at(pt(10000, 0)),
        Order {
            append: true,
            ..Order::new(Op::Move).one(id).at(pt(8000, 2000))
        },
        Order::new(Op::Scan).one(id),
        Order::new(Op::Reload).one(id),
    ] {
        w.submit(0, &c).unwrap()
    }
    schedule(&mut w.units);
    let t = &w.unit(id).unwrap().queue;
    assert_eq!(
        t.iter().map(|t| t.running).collect::<Vec<_>>(),
        [true, false, true, true]
    );
    let first = t[0].id;
    w.submit(
        0,
        &Order {
            command: first,
            ..Order::new(Op::Cancel).one(id)
        },
    )
    .unwrap();
    schedule(&mut w.units);
    assert!(w.unit(id).unwrap().queue.iter().all(|t| t.running));
}
