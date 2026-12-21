use w22_core::{
    protocol::{catalog::*, math::*, orders::*, state::*},
    world::World,
};

fn run(w: &mut World, ticks: i64) {
    for _ in 0..ticks {
        w.step()
    }
}
#[test]
fn one_click_salvage_to_assembly() {
    let mut w = World::new(482731, 2).unwrap();
    let v = w.view(0);
    let at = v
        .piles
        .iter()
        .find(|p| p.label == "Лёгкое вооружение")
        .unwrap()
        .id;
    let id = v.units[0].body.id;
    w.submit(0, &Order::new(Op::Collect).one(id).target(at)).unwrap();
    for _ in 0..6000 {
        w.step();
        if w.unit(id).unwrap().idle()
            && w.players[0].reception.flights.is_empty()
            && w.players[0].reception.parked.is_empty()
        {
            break;
        }
    }
    let v = w.view(0);
    assert!(
        v.stats.gathered >= 9,
        "{:?} {:?} {:?}",
        v.units[0].queue,
        v.units[0].program,
        v.log
    );
    let b = &defaults()[2];
    let ids = b
        .parts
        .iter()
        .map(|&kind| {
            v.warehouse
                .iter()
                .find(|k| k.kind == kind && k.acceptable())
                .unwrap_or_else(|| {
                    panic!(
                        "no {kind:?} in {:?}",
                        v.warehouse
                            .iter()
                            .map(|t| (t.kind, t.condition))
                            .collect::<Vec<_>>()
                    )
                })
                .id
        })
        .collect();
    w.submit(0, &Order::build(ids, b.name.clone())).unwrap();
    run(&mut w, 15 * HZ);
    let after = w.view(0);
    assert_eq!(after.units.len(), 3);
    assert_eq!(after.stats.built, 1);
    assert!(after.units[2].body.air && after.units[2].body.weapon == Some(Weapon::Light));
    assert_eq!(v.center.hp, after.center.hp);
}
fn duel() -> (World, Id, Id) {
    let mut w = World::new(91, 2).unwrap();
    let at = pt(5000, 0);
    let b = &defaults()[2];
    let items = w.players[0].allocate(&b.parts);
    let u = w.players[0].create_unit(items, at, 0, &b.name).unwrap();
    let id = u.body.id;
    w.units.insert(2, u);
    let victim = &mut w.units[4];
    victim.body.at = at.offset(-12000, 0);
    let target = victim.body.id;
    w.players[0].center.at = at.offset(0, 25000);
    w.field.refresh(&w.players);
    w.observe();
    w.submit(0, &Order::new(Op::Attack).one(id).target(target))
        .unwrap();
    (w, id, target)
}

#[test]
fn aim_back_while_moving_forward_and_scan_then_keep_the_projectile_in_flight() {
    let (mut w, id, target) = duel();
    w.submit(0, &Order::new(Op::Move).one(id).at(pt(19500, 0)))
        .unwrap();
    w.submit(0, &Order::new(Op::Scan).one(id)).unwrap();
    w.step();
    let u = w.unit(id).unwrap();
    assert!(u.scan_until > 0 && u.body.travel > 0 && u.body.aim != u.body.heading && u.shot == 0);
    run(&mut w, 8);
    let u = w.unit(id).unwrap();
    assert_eq!(u.body.aim, 18000);
    assert_eq!(u.body.heading, 0);
    for _ in 0..2 * HZ {
        w.step();
        if !w.shots.is_empty() {
            break;
        }
    }
    let u = w.unit(id).unwrap();
    assert_eq!(u.body.shot_tick, w.tick);
    assert!(u.has(TaskKind::Move) && u.has(TaskKind::Fire));
    let before = w.live(target).unwrap().hp;
    let s = w.shots[0].clone();
    assert_eq!(s.target, target);
    w.submit(0, &Order::new(Op::Stop).one(id)).unwrap();
    assert!(w.unit(id).unwrap().queue.is_empty());
    assert_eq!(w.shots.len(), 1);
    run(&mut w, 10);
    assert!(w.shots.is_empty());
    assert!(w.live(target).unwrap().hp < before);
}

#[test]
fn same_shot_for_all_seeds_uses_the_state_at_discharge() {
    let (base, id, target) = duel();
    for state in [1, 49, 50, 75, 94, 100] {
        let expected = ((15i64 * state + 50) / 100).max(1);
        let mut reference = None;
        for seed in (0..100u64).chain([u64::MAX]) {
            let mut w = base.clone();
            // The same layout and sight lines, a different tick stream.
            w.seed = seed;
            let u = w.units.iter_mut().find(|u| u.body.id == id).unwrap();
            u.parts.iter_mut().find(|p| p.id == u.gun).unwrap().condition = state;
            for _ in 0..4 * HZ {
                w.step();
                if !w.shots.is_empty() {
                    break;
                }
            }
            let shot = w.shots.first().unwrap().clone();
            assert_eq!(shot.damage, expected);
            assert_eq!(shot.impact, w.unit(target).unwrap().body.at);
            let u = w.units.iter_mut().find(|u| u.body.id == id).unwrap();
            u.parts.iter_mut().find(|p| p.id == u.gun).unwrap().condition = 1;
            let delay = shot.due - w.tick;
            run(&mut w, delay);
            let h = w.unit(target).unwrap().systems.last_hit.as_ref().unwrap();
            let result = (h.hull, h.armor, h.wear.clone());
            assert_eq!(
                h.hull + h.armor + h.wear.iter().map(|(_, loss)| loss).sum::<i64>(),
                expected
            );
            assert_eq!(reference.get_or_insert_with(|| result.clone()), &result);
        }
    }
}
#[test]
fn the_last_observation_is_not_a_live_tracking_feed() {
    let (mut w, id, target) = duel();
    run(&mut w, BATCH);
    let old = w.view(0).contact(target).unwrap().body;
    w.units[4].body.at = pt(-308000, 139000);
    run(&mut w, 10 * BATCH);
    let v = w.view(0);
    let contact = v.contact(target).unwrap();
    assert!(!contact.visible && contact.seen < v.tick);
    assert_eq!(contact.body, old);
    assert_eq!(
        w.submit(0, &Order::new(Op::Attack).one(id).target(target)),
        Err("CONTACT")
    );
    assert_eq!(w.unit(id).unwrap().target, 0);
    assert!(w.shots.is_empty() && w.unit(id).unwrap().shot == 0)
}

#[test]
fn independent_clients_agree_after_recovering_from_a_checkpoint() {
    let (mut w, id, _) = duel();
    let command = Order::new(Op::Move).one(id).at(pt(12500, 0));
    w.advance(&[vec![command], vec![]]);
    let mut recovered = w.clone();
    for _ in 0..60 {
        w.advance(&[]);
        recovered.advance(&[]);
        if w.tick % 120 == 0 {
            assert_eq!(w.digest(), recovered.digest())
        }
    }
    assert_eq!(w.digest(), recovered.digest());
}

#[test]
fn simultaneous_destruction_is_a_draw_and_the_result_cannot_be_changed() {
    let mut w = World::new(7727, 2).unwrap();
    for i in 0..2 {
        let v = w.players[i].center;
        w.shots.push(w22_core::world::Projectile {
            focus: 0,
            precision: false,
            source: 0,
            side: 1 - i,
            target: v.id,
            ap: false,
            damage: v.hp,
            tick: 0,
            due: 2,
            impact: v.at,
        });
    }
    run(&mut w, 30);
    let result = w.view(0).finished.unwrap();
    assert_eq!(result.winner, None);
    assert_eq!(result.tick, 2);
    assert!(!result.incomplete);
    assert_eq!(w.submit(1, &Order::new(Op::Resign)), Err("ENDED"));
}
