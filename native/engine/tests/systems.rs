use w22_core::{
    protocol::{
        catalog::{
            Part::{self, *},
            defaults,
        },
        math::*,
        orders::{Op, Order},
        state::*,
    },
    world::World,
};

#[path = "systems/battery.rs"]
mod battery;

fn arena() -> World {
    let mut w = World::new(73, 2).unwrap();
    w.units.clear();
    w.players[0].center.at = pt(-23000, -20000);
    w.players[1].center.at = pt(40000, 13000);
    w.field.refresh(&w.players);
    w
}
fn add(w: &mut World, side: usize, kinds: &[Part], at: Pos) -> Id {
    let p = &mut w.players[side];
    let parts = p.allocate(kinds);
    let mut u = p.create_unit(parts, at, 0, "Тест").unwrap();
    if u.body.air {
        u.body.lift = 24000 - w.field.map.ground(at)
    }
    let id = u.body.id;
    w.units.push(u);
    w.units.sort_by_key(|u| u.body.id);
    w.observe();
    id
}
fn unit(w: &mut World, id: Id) -> &mut Unit {
    w.units.iter_mut().find(|u| u.body.id == id).unwrap()
}
fn run(w: &mut World, n: i64) {
    for _ in 0..n {
        w.step()
    }
}
fn gun(kind: Part, ammo: Part) -> Vec<Part> {
    let mut list = defaults()[3].parts.clone();
    list.retain(|p| !matches!(p, GunMedium | AmmoMedium));
    list.extend([kind, ammo]);
    list
}
fn press() -> Vec<Part> {
    let mut list = defaults()[4].parts.clone();
    list.retain(|p| !matches!(p, GunHeavy | AmmoHeavy));
    list.extend([Press, Rotor, Regulator, Bearing]);
    list
}

#[test]
fn radar_needs_continuous_reciprocal_visibility_and_the_flare_only_covers_retreat() {
    let mut w = arena();
    let aa = add(
        &mut w,
        0,
        &[
            HullS, MotorLight, TrackLight, TrackLight, Cell, Cpu, Wave, AntiAir, AmmoAa,
        ],
        pt(-17000, 0),
    );
    let plane = add(&mut w, 1, &defaults()[0].parts, pt(42000, 0));
    run(&mut w, 48);
    assert_eq!(w.unit(aa).unwrap().shot, 0);
    assert!(!w.view(0).contacts.iter().any(|c| c.body.id == plane));
    assert_eq!(w.view(0).radar[0].lock_ready, 49);
    w.submit(1, &Order::new(Op::Flare).one(plane)).unwrap();
    let retreat = Order::new(Op::Move).one(plane).at(pt(47000, 0));
    w.submit(1, &retreat).unwrap();
    run(&mut w, 22);
    assert_eq!(w.unit(aa).unwrap().shot, 0);
    assert!(w.view(1).radar.is_empty());
    assert_eq!(w.submit(1, &Order::new(Op::Flare).one(plane)), Err("NO_DECOY"));
    w.submit(1, &Order::new(Op::Move).one(plane).at(pt(38000, 0)))
        .unwrap();
    run(&mut w, 2);
    assert_eq!(w.unit(aa).unwrap().shot, 1);
    unit(&mut w, plane).body.at = pt(74000, 0);
    w.step();
    assert!(w.view(0).radar.is_empty());
    unit(&mut w, plane).body.at = pt(43000, 0);
    w.step();
    assert_eq!(w.view(0).radar[0].lock_ready, w.tick + 48);
}

#[test]
fn command_center_resists_direct_fire_by_weapon_and_ammunition() {
    for (parts, nominal, hits, magazines) in [
        (defaults()[2].parts.clone(), 2, 960, 27),
        (gun(GunMedium, AmmoMedium), 10, 192, 7),
        (gun(GunPrecision, AmmoMedium), 8, 240, 8),
        (gun(GunMedium, AmmoAp), 20, 96, 5),
        (gun(GunPrecision, AmmoAp), 20, 96, 5),
        (defaults()[4].parts.clone(), 40, 48, 2),
    ] {
        for condition in [50, 75, 100] {
            let mut w = arena();
            let base = w.players[1].center;
            let position = base.at.offset(-21000, 0);
            w.players[0].center.at = position.offset(0, -18000);
            w.field.refresh(&w.players);
            let id = add(&mut w, 0, &parts, position);
            let u = unit(&mut w, id);
            let cap = u.rounds();
            u.parts.iter_mut().find(|k| k.id == u.gun).unwrap().condition = condition;
            w.submit(0, &Order::new(Op::Attack).one(id).target(base.id))
                .unwrap();
            for _ in 0..4 * HZ {
                w.step();
                if w.players[1].center.hp < base.hp {
                    break;
                }
            }
            let damage = base.hp - w.players[1].center.hp;
            assert_eq!(
                damage,
                (nominal * condition + 50) / 100,
                "{parts:?} at {condition}"
            );
            assert_eq!(w.unit(id).unwrap().rounds(), cap - 1);
            if condition == 100 {
                assert_eq!((base.hp + damage - 1) / damage, hits);
                assert_eq!((hits + cap - 1) / cap, magazines);
            }
        }
    }
}

#[test]
fn visible_area_is_only_a_position_and_radius_and_an_artillery_shot_survives_its_owner() {
    let mut w = arena();
    let mortar = add(&mut w, 0, &gun(Art, AmmoArt), pt(-14000, 0));
    let goal = w.players[1].center.at;
    let order = Order::new(Op::Salvo).one(mortar).at(goal);
    assert_eq!(w.submit(0, &order), Err("CONTACT"));
    let eye = add(&mut w, 0, &defaults()[0].parts, pt(10000, 0));
    let air = add(&mut w, 1, &defaults()[0].parts, pt(34000, 15000));
    let victim = add(&mut w, 1, &defaults()[1].parts, goal.offset(0, 7000));
    assert_eq!(
        w.submit(0, &Order::new(Op::Salvo).one(mortar).at(pt(0, 0))),
        Err("RANGE")
    );
    w.submit(0, &order).unwrap();
    for _ in 0..300 {
        w.step();
        if !w.areas.is_empty() {
            break;
        }
    }
    let due = w.areas[0].due;
    let view = w.view(0);
    let flight = view
        .effects
        .iter()
        .find(|f| f.source == mortar && f.kind == EffectKind::Shot)
        .unwrap();
    assert_eq!((flight.end, flight.tick + flight.flight), (goal, due));
    assert_eq!(w.unit(mortar).unwrap().rounds(), AmmoArt.capacity() - 1);
    let blast = &w.areas[0];
    assert_eq!((blast.damage, blast.center_damage), (84, 160));
    assert_eq!(
        w.players[1].center.hp,
        2 * AmmoArt.capacity() * blast.center_damage
    );
    let a = w.view(1).aim;
    assert_eq!(
        serde_json::to_value(a).unwrap(),
        serde_json::json!([{"at":goal,"radius":8000}])
    );
    unit(&mut w, air).body.at = pt(300000, -21000);
    w.observe();
    assert!(w.view(1).aim.is_empty());
    unit(&mut w, eye).body.at = pt(300000, 300000);
    w.units.retain(|u| u.body.id != mortar);
    let dt = due - w.tick;
    run(&mut w, dt - 1);
    assert_eq!(w.players[1].center.hp, 1920);
    w.step();
    assert_eq!(w.players[1].center.hp, 1760);
    assert!(w.unit(victim).is_some());
    assert!(w.areas.is_empty());
}

#[test]
fn press_needs_five_stationary_seconds_and_the_right_is_reserved_once() {
    let mut w = arena();
    let frame = press();
    let at = w.players[1].center.at.offset(-11200, 0);
    w.players[0].center.at = at.offset(-24000, 0);
    w.field.refresh(&w.players);
    let id = add(&mut w, 0, &frame, at);
    let order = Order::new(Op::Pulse).one(id);
    w.submit(0, &order).unwrap();
    run(&mut w, 80);
    w.submit(0, &Order::new(Op::Move).one(id).at(at.offset(-6000, 0)))
        .unwrap();
    run(&mut w, 200);
    assert!(!w.unit(id).unwrap().has(TaskKind::Pulse));
    assert_eq!(w.unit(id).unwrap().systems.strikes, 0);
    w.submit(0, &Order::new(Op::Stop).one(id)).unwrap();
    unit(&mut w, id).body.at = at;
    w.submit(0, &order).unwrap();
    run(&mut w, 299);
    assert_eq!(w.players[1].center.hp, 1920);
    w.step();
    assert_eq!(w.players[1].center.hp, 1200);
    assert_eq!(w.unit(id).unwrap().systems.strikes, 1);
    let p = &mut w.players[0];
    p.tier = 2;
    for _ in 0..2 {
        let kit = p.allocate(&frame);
        let ids = kit.iter().map(|k| k.id).collect();
        p.warehouse.extend(kit);
        let expected = if p.queue.is_empty() {
            Ok(())
        } else {
            Err("PRESS_LIMIT")
        };
        assert_eq!(p.produce(w.tick, &Order::build(ids, "Пресс".into()), 0), expected);
    }
}

#[test]
fn precision_requires_the_exact_observed_component_and_ap_prefers_it() {
    let mut w = arena();
    let source = add(&mut w, 0, &gun(GunPrecision, AmmoAp), pt(-10000, 0));
    let target = add(&mut w, 1, &defaults()[3].parts, pt(6000, 0));
    unit(&mut w, target).auto_fire = false;
    let contact = w.view(0).contact(target).unwrap().clone();
    let id = contact
        .installed
        .iter()
        .filter(|k| k.kind == MotorHeavy)
        .nth(1)
        .unwrap()
        .id;
    let attack = Order {
        target_part: id,
        ..Order::new(Op::Attack).one(source).target(target)
    };
    assert_eq!(
        w.submit(
            0,
            &Order {
                target_part: 999999,
                ..attack.clone()
            }
        ),
        Err("AIM_UNAVAILABLE")
    );
    w.submit(0, &attack).unwrap();
    run(&mut w, 120);
    let victim = w.unit(target).unwrap();
    let hit = victim.systems.last_hit.as_ref().unwrap();
    assert_eq!(hit.wear[0], (id, 17));
    assert_eq!(
        hit.hull + hit.armor + hit.wear.iter().map(|k| k.1).sum::<i64>(),
        20
    );
    assert_eq!(w.unit(source).unwrap().rounds(), AmmoAp.capacity() - 1)
}

const SPIDER: &[Part] = &[HullXs, Wave, Tool, Cpu, Cpu, Cell];

#[test]
fn passenger_tracks_the_moving_roof_and_transfers_only_control_at_commit() {
    let mut w = arena();
    w.players[0].center.at = pt(-19000, -14000);
    w.field.refresh(&w.players);
    let a = add(&mut w, 0, SPIDER, pt(3300, 0));
    let b = add(&mut w, 1, &defaults()[1].parts, pt(5000, 0));
    let first = unit(&mut w, a).spare_cpu().unwrap().id;
    let payload = w.players[1].allocate(&[Cell, MotorLight]);
    unit(&mut w, b).cargo = payload.clone();
    let enemy_cpu = w
        .unit(b)
        .unwrap()
        .parts
        .iter()
        .find(|c| c.kind == Cpu)
        .unwrap()
        .id;
    w.submit(0, &Order::new(Op::BoardSwap).one(a).target(b)).unwrap();
    w.step();
    w.submit(1, &Order::new(Op::Move).one(b).at(pt(23000, 0)))
        .unwrap();
    run(&mut w, 35);
    let spider = w.unit(a).unwrap();
    let vehicle = w.unit(b).unwrap();
    assert_eq!(spider.body.at, vehicle.body.at);
    assert_eq!(spider.body.lift, vehicle.body.height);
    assert_eq!(spider.body.riding, b);
    assert!(vehicle.systems.rider_mass > 0);
    assert!(w.view(1).aim.is_empty());
    let mut alternative = w.clone();
    alternative.submit(0, &Order::new(Op::Stop).one(a)).unwrap();
    assert_eq!(alternative.unit(a).unwrap().body.riding, 0);
    assert_eq!(alternative.unit(a).unwrap().spare_cpu().unwrap().id, first);
    assert_eq!(alternative.unit(b).unwrap().systems.rider_mass, 0);
    let mut silent = w.clone();
    silent.players[0].center.at = pt(-35000, -20000);
    run(&mut silent, 180);
    assert_eq!(silent.unit(b).unwrap().body.side, 1);
    assert_eq!(silent.unit(a).unwrap().spare_cpu().unwrap().id, first);
    assert_eq!(silent.unit(a).unwrap().body.riding, 0);
    run(&mut w, 179);
    assert_eq!(w.unit(b).unwrap().body.side, 1);
    assert!(w.unit(b).unwrap().body.at.x > 7000);
    w.step();
    let victim = w.unit(b).unwrap();
    assert_eq!(
        (victim.body.side, victim.body.paint),
        (0, 1),
        "{:?}",
        w.players[0].log
    );
    assert_eq!(victim.cargo, payload);
    assert!(victim.queue.is_empty());
    assert_eq!(victim.systems.rider_mass, 0);
    let spare = w.unit(a).unwrap().spare_cpu().unwrap();
    assert_eq!((spare.id, spare.condition), (enemy_cpu, 0));
    assert_eq!(w.unit(a).unwrap().body.riding, 0);
    assert!(victim.parts.iter().any(|k| k.id == first));
    assert!(w.view(0).contact(b).is_none());
    assert_eq!(w.submit(1, &Order::new(Op::Stop).one(b)), Err("OWNERSHIP"));
}

#[test]
fn passengers_cannot_share_a_roof_and_an_interrupted_swap_keeps_the_spare() {
    let mut w = arena();
    let a = add(&mut w, 0, SPIDER, pt(3300, 0));
    let c = add(&mut w, 0, SPIDER, pt(5000, 1700));
    let b = add(&mut w, 1, &defaults()[1].parts, pt(5000, 0));
    w.submit(0, &Order::new(Op::BoardSwap).group(vec![a, c]).target(b))
        .unwrap();
    w.step();
    assert_eq!(w.unit(c).unwrap().body.riding, 0);
    assert!(w.players[0].log.iter().any(|k| k.code == "PLACEMENT_BLOCKED"));
    w.submit(0, &Order::new(Op::Stop).one(a)).unwrap();
    w.submit(0, &Order::new(Op::SwapCpu).one(c).target(b)).unwrap();
    run(&mut w, 120);
    unit(&mut w, b).body.at = pt(12000, 0);
    run(&mut w, 61);
    assert_eq!(w.unit(b).unwrap().body.side, 1);
    assert!(w.unit(c).unwrap().spare_cpu().unwrap().acceptable());
}

#[test]
fn contact_and_drop_are_local_consumables_and_only_the_correct_stock_can_rearm() {
    let mut w = arena();
    let a = add(
        &mut w,
        0,
        &[
            HullS, MotorLight, TrackLight, TrackLight, Cpu, Wave, Cell, Contact,
        ],
        pt(2800, 0),
    );
    let b = add(&mut w, 1, &defaults()[1].parts, pt(5000, 0));
    w.submit(0, &Order::new(Op::Touch).one(a).target(b)).unwrap();
    assert_eq!(
        w.submit(0, &Order::new(Op::Move).one(a).at(pt(0, 0))),
        Err("BUSY")
    );
    run(&mut w, 44);
    assert!(w.view(1).aim.is_empty());
    assert!(w.unit(a).is_some());
    w.step();
    assert!(w.unit(a).is_none() && w.unit(b).is_none());
    let mut w = World::new(72, 2).unwrap();
    let dock = w.players[0].shop.receiving();
    let plane = add(&mut w, 0, &[HullS, Jet, Wave, Cell, Cpu, Drop], dock);
    w.submit(0, &Order::new(Op::Flare).one(plane)).unwrap();
    w.submit(0, &Order::new(Op::Release).one(plane)).unwrap();
    assert_eq!(w.unit(plane).unwrap().systems.flare_until, 0);
    assert_eq!(
        w.submit(0, &Order::new(Op::Release).one(plane)),
        Err("NO_PAYLOAD")
    );
    let spare = w.players[0].allocate(&[Drop])[0];
    w.players[0].warehouse.push(spare);
    run(&mut w, 120);
    assert_eq!(w.unit(plane).unwrap().body.lift, 0);
    let order = Order {
        item: spare.id,
        ..Order::new(Op::Service).one(plane)
    };
    assert_eq!(
        w.submit(
            0,
            &Order {
                item: spare.id + 1,
                ..order.clone()
            }
        ),
        Err("STOCK")
    );
    w.submit(0, &order).unwrap();
    run(&mut w, 240);
    let u = w.unit(plane).unwrap();
    assert!(u.parts.contains(&spare));
    assert!(u.systems.flare && !u.systems.dropped);
}
