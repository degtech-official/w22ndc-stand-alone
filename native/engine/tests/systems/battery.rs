use super::*;
use w22_core::protocol::{
    catalog::{Item, Weapon},
    fitting::{Issue, claim, inspect, issues, measure},
};

#[test]
fn the_frame_limits_exposed_pairs_and_slot_order_survives_reservation() {
    for (index, max) in [(0, 1), (2, 2), (3, 3), (4, 5)] {
        let mut parts = defaults()[index].parts.clone();
        if index == 0 {
            parts.retain(|p| *p != Locator);
        }
        while parts.iter().filter(|p| p.gun().is_some()).count() < max {
            parts.extend([GunLight, AmmoLight]);
        }
        let items: Vec<_> = parts
            .iter()
            .enumerate()
            .map(|(i, &k)| Item::new(k, 400 - i as i64))
            .collect();
        let ids = items.iter().map(|k| k.id).collect::<Vec<_>>();
        let reserved = claim(&items, &ids).unwrap();
        let kit = measure(&reserved).unwrap();
        assert_eq!(kit.hull.gun_limit(), max);
        assert_eq!(kit.weapon, parts.iter().find_map(|k| k.gun()));
        parts.extend([GunLight, AmmoLight]);
        assert_eq!(inspect(&parts), Err("GUN_LIMIT"));
        assert!(
            issues(&parts)
                .iter()
                .any(|e| matches!(e, Issue::Weapons{max: n,..} if *n == max))
        );
    }
    let parts = [
        HullS, MotorLight, TrackLight, TrackLight, Cell, Cpu, Wave, GunLight, AmmoLight, GunLight, AmmoLight,
    ];
    let items: Vec<_> = parts
        .into_iter()
        .enumerate()
        .map(|(i, k)| Item::new(k, 500 - i as i64))
        .collect();
    assert!(measure(&items).is_ok());
    let mut broken = gun(GunMedium, AmmoAp);
    broken.extend([GunPrecision, AntiAir, AmmoAa]);
    assert!(matches!(
        issues(&broken).as_slice(),
        [Issue::Magazine {
            gun: GunPrecision,
            number: 2
        }]
    ));
    broken.push(AmmoMedium);
    assert!(inspect(&broken).is_ok());
}

#[test]
fn ground_only_weapons_reject_air_with_or_without_a_manual_order() {
    for (w, m) in [
        (GunMedium, AmmoMedium),
        (GunPrecision, AmmoAp),
        (GunHeavy, AmmoHeavy),
    ] {
        let mut world = arena();
        let source = add(&mut world, 0, &gun(w, m), pt(-12000, 0));
        let plane = add(&mut world, 1, &defaults()[0].parts, pt(5000, 0));
        world.players[1].center.at = pt(180000, 180000);
        world.field.refresh(&world.players);
        world.observe();
        assert!(world.view(0).contact(plane).unwrap().visible);
        assert_eq!(
            world.submit(0, &Order::new(Op::Attack).one(source).target(plane)),
            Err("GROUND_TARGET")
        );
        run(&mut world, 210);
        assert_eq!(world.unit(source).unwrap().shot, 0);
        assert_eq!(
            world.unit(plane).unwrap().body.hp,
            world.unit(plane).unwrap().body.max_hp
        );
    }
}

#[test]
fn ordered_heavy_fire_and_two_independent_air_defenses_keep_their_rates() {
    let mut w = arena();
    let mut kit = defaults()[4].parts.clone();
    kit.extend([AntiAir, AmmoAa, AntiAir, AmmoAa]);
    let center = w.players[1].center;
    let at = center.at.offset(-21000, 0);
    w.players[0].center.at = at.offset(0, -18000);
    w.field.refresh(&w.players);
    let id = add(&mut w, 0, &kit, at);
    let plane = add(&mut w, 1, &defaults()[2].parts, at.offset(0, 17000));
    unit(&mut w, plane).auto_fire = false;
    w.submit(0, &Order::new(Op::Attack).one(id).target(center.id))
        .unwrap();
    run(&mut w, 55);
    let u = w.unit(id).unwrap();
    assert_eq!((u.shot, u.target), (1, center.id));
    assert_eq!(w.players[1].center.hp, center.hp - 40);
    for a in &u.secondary {
        assert_eq!((a.target, a.shot, a.rounds(u)), (plane, 1, AmmoAa.capacity() - 1));
        assert!(a.aim != u.body.aim);
    }
    assert_eq!(u.secondary[0].shot_tick, u.secondary[1].shot_tick);
    let tick = u.secondary[0].shot_tick;
    run(&mut w, Weapon::Aa.spec().cycle);
    let u = w.unit(id).unwrap();
    assert!(
        u.secondary
            .iter()
            .all(|a| a.shot == 2 && a.shot_tick - tick == Weapon::Aa.spec().cycle)
    );
    assert_ne!(u.secondary[0].mag, u.secondary[1].mag);
}

#[test]
fn five_barrels_do_not_share_cooldowns_or_rounds_and_replay_matches() {
    fn battle() -> ([u8; 32], i64) {
        let mut w = arena();
        let mut kit = defaults()[4].parts.clone();
        for _ in 0..4 {
            kit.extend([GunHeavy, AmmoHeavy]);
        }
        let center = w.players[1].center;
        let at = center.at.offset(-21000, 0);
        w.players[0].center.at = at.offset(0, -18000);
        w.field.refresh(&w.players);
        let id = add(&mut w, 0, &kit, at);
        let order = Order::new(Op::Attack).one(id).target(center.id);
        w.submit(0, &order).unwrap();
        run(&mut w, 240);
        let u = w.unit(id).unwrap();
        assert_eq!(u.stations().count(), 5);
        assert!(
            u.stations()
                .all(|s| s.shot == 2 && s.rounds(u) == 22 && s.shot_tick == u.body.shot_tick)
        );
        assert_eq!(u.total_rounds(), 110);
        assert_eq!(u.reserve(), 0);
        assert_eq!(w.players[1].center.hp, center.hp - 400);
        (w.digest(), u.body.shot_tick)
    }
    assert_eq!(battle(), battle());
}

#[test]
fn extra_magazine_detonates_once_through_armor_and_empty_one_is_safe() {
    for rounds in [0, 12, 24] {
        let mut w = arena();
        let mut kit = defaults()[4].parts.clone();
        kit.extend([GunHeavy, AmmoHeavy, Plate, Plate, Plate, Plate]);
        let id = add(&mut w, 0, &kit, pt(0, 0));
        let u = unit(&mut w, id);
        let a = u.secondary[0];
        let k = u.parts.iter_mut().find(|k| k.id == a.mag).unwrap();
        k.condition = 50;
        k.rounds = rounds;
        u.auto_fire = false;
        let hp = u.body.hp;
        let impact = |w: &mut World| {
            w.shots.push(w22_core::world::Projectile {
                precision: false,
                ap: false,
                focus: 0,
                source: 2,
                side: 1,
                target: id,
                damage: 42,
                tick: w.tick,
                due: w.tick + 1,
                impact: pt(0, 0),
            });
            w.step();
        };
        impact(&mut w);
        let u = w.unit(id).unwrap();
        let hit = u.systems.last_hit.as_ref().unwrap();
        assert_eq!(hit.armor, 38);
        assert_eq!(hit.wear[0], (a.gun, 42));
        assert_eq!(hit.detonations.len(), usize::from(rounds > 0));
        assert_eq!(hp - u.body.hp, 3 + rounds * 100 / 24);
        assert_eq!(a.rounds(u), 0);
        assert_eq!(u.rounds(), 24);
        impact(&mut w);
        assert!(
            w.unit(id)
                .unwrap()
                .systems
                .last_hit
                .as_ref()
                .unwrap()
                .detonations
                .is_empty()
        );
        assert_eq!(
            w.view(0).log.iter().filter(|e| e.code == "DETONATION").count(),
            usize::from(rounds > 0)
        );
    }
}

#[test]
fn precision_damage_to_the_primary_magazine_can_trigger_an_internal_blast() {
    let mut w = arena();
    let source = add(&mut w, 0, &gun(GunPrecision, AmmoAp), pt(-10000, 0));
    let target = add(&mut w, 1, &defaults()[3].parts, pt(6000, 0));
    let unit = unit(&mut w, target);
    unit.auto_fire = false;
    let mag = unit.mag;
    unit.parts.iter_mut().find(|k| k.id == mag).unwrap().condition = 40;
    w.observe();
    w.submit(
        0,
        &Order {
            target_part: mag,
            ..Order::new(Op::Attack).one(source).target(target)
        },
    )
    .unwrap();
    run(&mut w, 100);
    let u = w.unit(target).unwrap();
    assert_eq!(u.rounds(), 0);
    assert!(!u.loaded);
    assert_eq!(u.systems.last_hit.as_ref().unwrap().detonations[0].damage, 42);
}

#[test]
fn each_empty_mount_selects_a_different_spare_and_keeps_its_pair() {
    let mut w = arena();
    let mut parts = gun(GunMedium, AmmoMedium);
    parts.extend([GunLight, AmmoLight, GunLight, AmmoLight]);
    let dock = w.players[0].shop.lanes[0].at;
    w.players[0].center.at = dock.offset(12000, 0);
    let id = add(&mut w, 0, &parts, dock);
    let spares = w.players[0].allocate(&[AmmoLight, AmmoLight]);
    w.players[0].warehouse = spares.clone();
    let u = unit(&mut w, id);
    u.auto_fire = false;
    for k in &mut u.parts {
        if k.kind == AmmoLight {
            k.rounds = 0;
        }
    }
    run(&mut w, 2);
    assert_eq!(
        w.unit(id)
            .unwrap()
            .queue
            .iter()
            .filter(|t| t.kind == TaskKind::Reload && t.running)
            .count(),
        2
    );
    run(&mut w, 96);
    let u = w.unit(id).unwrap();
    assert_eq!(u.rounds(), AmmoMedium.capacity());
    assert_eq!(u.secondary[0].mag, spares[0].id);
    assert_eq!(u.secondary[1].mag, spares[1].id);
    assert!(w.players[0].warehouse.is_empty());
}

#[test]
fn duplicate_artillery_and_direct_fire_can_work_together() {
    let mut w = arena();
    let mut kit = defaults()[4].parts.clone();
    kit.extend([Art, AmmoArt, Art, AmmoArt]);
    let center = w.players[1].center;
    let at = center.at.offset(-45000, 0);
    w.players[0].center.at = at.offset(0, -15000);
    w.field.refresh(&w.players);
    let id = add(&mut w, 0, &kit, at);
    add(&mut w, 0, &defaults()[0].parts, center.at.offset(-16000, 12000));
    w.submit(0, &Order::new(Op::Attack).one(id).target(center.id))
        .unwrap();
    w.submit(0, &Order::new(Op::Salvo).one(id).at(center.at)).unwrap();
    run(&mut w, 120);
    assert_eq!(w.areas.len(), 2);
    assert!(w.unit(id).unwrap().stations().all(|s| s.shot == 1));
    run(&mut w, 160);
    assert_eq!(w.players[1].center.hp, center.hp - 2 * 40 - 2 * 160);
}

#[test]
fn full_heavy_batteries_can_finish_an_open_center_but_need_cover() {
    fn siege(barrels: usize, defended: bool) -> (i64, i64) {
        let mut w = arena();
        let base = defaults()[4].parts.clone();
        let mut kit = base.clone();
        for _ in 1..barrels {
            kit.extend([GunHeavy, AmmoHeavy]);
        }
        let center = w.players[1].center;
        let at = center.at.offset(-21000, 0);
        w.players[0].center.at = at.offset(0, -18000);
        w.players[0].warehouse.clear();
        w.field.refresh(&w.players);
        let id = add(&mut w, 0, &kit, at);
        w.submit(0, &Order::new(Op::Attack).one(id).target(center.id))
            .unwrap();
        if defended {
            let guard = add(&mut w, 1, &base, at.offset(0, 17000));
            w.submit(1, &Order::new(Op::Attack).one(guard).target(id))
                .unwrap();
        }
        let mut last_hit = 0;
        for _ in 0..(25 * Weapon::Heavy.spec().cycle) {
            let before = w.players[1].center.hp;
            w.step();
            if w.players[1].center.hp != before {
                last_hit = w.tick;
            }
            if w.players[1].center.hp == 0 || (w.unit(id).is_none() && w.shots.is_empty()) {
                break;
            }
        }
        let damage = center.hp - w.players[1].center.hp;
        eprintln!("heavy {barrels}, defended {defended}, damage {damage}, last impact {last_hit}");
        (damage, last_hit)
    }
    let single = siege(1, false);
    let pair = siege(2, false);
    let five = siege(5, false);
    let guarded = siege(5, true);
    assert_eq!(single.0, CENTER_HP / 2);
    assert_eq!((pair.0, five.0), (CENTER_HP, CENTER_HP));
    assert_eq!(pair.1 - five.1, 14 * Weapon::Heavy.spec().cycle);
    assert!(guarded.0 < single.0);
}
