use w22_core::{
    protocol::{
        catalog::{
            Item,
            Part::{self, *},
            defaults,
        },
        math::*,
        orders::{Op, Order},
    },
    world::World,
};
fn new() -> World {
    let mut w = World::new(469, 2).unwrap();
    w.units.clear();
    w
}
fn add(w: &mut World, kinds: &[Part], at: Pos) -> Id {
    let p = &mut w.players[0];
    let parts = p.allocate(kinds);
    let u = p.create_unit(parts, at, 0, "Тест").unwrap();
    let id = u.body.id;
    w.units.push(u);
    w.observe();
    id
}
fn work(hand: bool) -> Vec<Part> {
    let mut kit = vec![HullS, MotorLight, TrackLight, TrackLight, Cpu, Wave, Cell, Tool];
    if hand {
        kit.push(Manipulator)
    }
    kit
}
fn gun() -> Vec<Part> {
    vec![
        HullS, MotorLight, TrackLight, TrackLight, Cpu, Wave, Cell, AntiAir, AmmoAa,
    ]
}
fn run(w: &mut World, n: i64) {
    for _ in 0..n {
        w.step()
    }
}
fn slot(w: &mut World, i: usize, p: Part) -> &mut Item {
    w.units[i].parts.iter_mut().find(|k| k.kind == p).unwrap()
}

#[test]
fn field_refit_can_restore_an_unreachable_recipient_without_recharging_or_rekeying() {
    let mut w = new();
    let dock = w.players[0].shop.receiving();
    let a = add(&mut w, &work(false), dock);
    let mut spare = Item::new(Cell, 412);
    spare.charge = 4150;
    w.players[0].warehouse.push(spare);
    w.submit(
        0,
        &Order {
            item: 412,
            ..Order::new(Op::LoadId).one(a)
        },
    )
    .unwrap();
    run(&mut w, 119);
    assert!(w.units[0].cargo.is_empty());
    assert_eq!(w.players[0].warehouse.len(), 1);
    w.step();
    assert_eq!(w.units[0].cargo[0].id, 412);
    let outside = dock.offset(0, -18000);
    w.units[0].body.at = outside;
    assert!(!w.players[0].near(&w.units[0]));
    let b = add(&mut w, &defaults()[1].parts, outside.offset(2100, 0));
    let before = w.units[0].cargo[0];
    let old = slot(&mut w, 1, Cell);
    let id = old.id;
    old.charge = 0;
    old.condition = 0;
    w22_core::power::balance(&mut w.units[1]);
    w.observe();
    assert!(!w.units[1].linked);
    w.submit(
        0,
        &Order {
            target_part: id,
            item: 412,
            ..Order::new(Op::Refit).one(a).target(b)
        },
    )
    .unwrap();
    run(&mut w, 239);
    assert_eq!(slot(&mut w, 1, Cell).id, id);
    w.step();
    assert_eq!(*slot(&mut w, 1, Cell), before);
    assert_eq!(w.units[0].cargo[0].id, id);
    run(&mut w, 12);
    assert!(w.view(0).unit(b).unwrap().linked);
}

#[test]
fn repair_pays_at_completion_and_restoring_a_disabled_component_requires_a_donor() {
    let mut w = new();
    let at = w.players[0].shop.receiving();
    let a = add(&mut w, &work(true), at);
    let b = add(&mut w, &defaults()[1].parts, at.offset(2300, 0));
    w.players[0].metal = 300;
    w.players[0].electronics = 300;
    w.submit(
        0,
        &Order {
            metal: 100,
            electronics: 100,
            ..Order::new(Op::LoadRaw).one(a)
        },
    )
    .unwrap();
    run(&mut w, 120);
    assert_eq!((w.players[0].metal, w.units[0].systems.metal), (200, 100));
    let spare = slot(&mut w, 1, TrackLight);
    let id = spare.id;
    spare.condition = 0;
    let mut cmd = Order {
        target_part: id,
        points: 8,
        ..Order::new(Op::Repair).one(a).target(b)
    };
    w.submit(0, &cmd).unwrap();
    w.step();
    assert_eq!(w.players[0].log.last().unwrap().code, "BAD_DONOR");
    let mut donor = Item::new(TrackLight, 414);
    donor.condition = 1;
    w.units[0].cargo.push(donor);
    cmd.item = 414;
    w.submit(0, &cmd).unwrap();
    run(&mut w, 100);
    w.submit(0, &Order::new(Op::Stop).one(a)).unwrap();
    assert_eq!(w.units[0].systems.metal, 100);
    assert_eq!(w.units[0].cargo, vec![donor]);
    w.submit(0, &cmd).unwrap();
    run(&mut w, 120 + 8 * 15 + TrackLight.spec().cut);
    assert_eq!(slot(&mut w, 1, TrackLight).condition, 8);
    assert!(w.units[0].cargo.is_empty());
    assert_eq!(w.players[0].metal, 200);
    assert_eq!(w.players[0].log.last().unwrap().code, "REPAIRED");
    w.units[1].body.hp = 44;
    w.submit(0, &Order::new(Op::Repair).one(a).target(b)).unwrap();
    run(&mut w, 500);
    assert_eq!(w.units[1].body.hp, w.units[1].body.max_hp * 4 / 5);
    assert!(w.units[0].systems.metal < 100);
}

#[test]
fn supply_never_substitutes_a_missing_serial_and_returns_broken_ammo_to_the_carrier() {
    let mut w = new();
    let at = w.players[0].shop.receiving().offset(0, -18000);
    let a = add(&mut w, &defaults()[1].parts, at);
    let b = add(&mut w, &gun(), at.offset(2550, 0));
    let old = slot(&mut w, 1, AmmoAa);
    old.condition = 0;
    old.rounds = 6;
    let broken = *old;
    w.units[0]
        .cargo
        .extend([Item::new(AmmoAa, 701), Item::new(AmmoAa, 702)]);
    let cmd = Order {
        item: 702,
        ..Order::new(Op::Supply).one(a).target(b)
    };
    w.submit(0, &cmd).unwrap();
    run(&mut w, 479);
    assert_eq!(w.units[0].cargo.len(), 2);
    let mut altered = w.clone();
    altered.units[0].cargo.pop();
    altered.step();
    assert_eq!(*slot(&mut altered, 1, AmmoAa), broken);
    assert_eq!(altered.units[0].cargo[0].id, 701);
    w.step();
    assert_eq!(w.units[1].rounds(), AmmoAa.capacity());
    assert_eq!(w.units[1].mag, 702);
    assert_eq!(w.units[0].cargo[1], broken);
    assert_eq!(w.players[0].log.last().unwrap().code, "SUPPLIED");
}
