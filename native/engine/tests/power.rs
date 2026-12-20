use w22_core::{
    power,
    protocol::{
        catalog::{Item, Part::*, salvage},
        math::*,
        orders::{Op, Order},
        state::Line,
    },
    world::World,
};

#[test]
fn debit_is_attached_to_the_cell_and_charging_is_parallel() {
    let mut w = World::new(47, 2).unwrap();
    let p = &mut w.players[0];
    let u = &mut w.units[0];
    let cells = |u: &w22_core::protocol::state::Unit| {
        u.parts
            .iter()
            .filter(|k| k.kind.battery())
            .map(Item::watt_hours)
            .collect::<Vec<_>>()
    };
    assert_eq!(cells(u), vec![2200; 4]);
    for _ in 0..15 * 60 * HZ {
        power::drain(u, 4000)
    }
    assert_eq!(cells(u), vec![1100; 4]);
    let index = u.parts.iter().position(|k| k.kind == Cell).unwrap();
    let serial = u.parts[index].id;
    let used = u.parts.remove(index);
    power::balance(u);
    assert_eq!((u.energy, u.max_energy), (15000, 30000));
    u.cargo.push(used);
    u.body.at = p.shop.receiving();
    for second in 1..=60 {
        power::update(second * HZ, p, u)
    }
    assert_eq!(cells(u), vec![2200; 3]);
    assert_eq!((u.cargo[0].id, u.cargo[0].watt_hours()), (serial, 2200));
    let cell = u.cargo.first_mut().unwrap();
    cell.condition = 50;
    power::limit(cell);
    cell.condition = 100;
    power::limit(cell);
    assert_eq!(cell.watt_hours(), 1100);
    u.body.air = true;
    u.body.lift = 101;
    power::update(61 * HZ, p, u);
    assert!(!u.charging);
    assert_eq!(u.cargo[0].watt_hours(), 1100);
}

#[test]
fn installing_unlocks_both_tiers_in_order_and_spares_stay_available() {
    let mut w = World::new(1, 2).unwrap();
    let p = &mut w.players[0];
    p.warehouse = p.allocate(&[BridgeCrane, ConveyorComponents, ConveyorComponents]);
    for a in &mut p.warehouse[1..] {
        a.condition = 74
    }
    p.install(33);
    assert_eq!(p.tier, 0);
    p.warehouse[1].condition = 75;
    p.install(34);
    assert_eq!(p.tier, 2);
    assert_eq!(p.warehouse.len(), 1);
    assert_eq!(p.warehouse[0].condition, 74);
}

#[test]
fn original_and_raw_materials_can_only_be_used_once() {
    let mut w = World::new(4, 2).unwrap();
    let make = Order::new(Op::Make).part(Rotor);
    let p = &mut w.players[0];
    assert_eq!((p.metal, p.electronics), (0, 0));
    p.tier = 2;
    p.metal = 500000;
    p.electronics = 500000;
    assert_eq!(p.produce(0, &make, 2), Err("RECYCLER"));
    p.recycler = Some(Line::default());
    assert_eq!(p.produce(0, &make, 2), Err("ORIGINAL_REQUIRED"));
    p.warehouse = p.allocate(&[Rotor]);
    p.produce(
        0,
        &Order {
            item: p.warehouse[0].id,
            ..Order::new(Op::Scrap)
        },
        2,
    )
    .unwrap();
    for _ in 0..Rotor.spec().cut {
        w.tick += 1;
        w.produce()
    }
    let p = &mut w.players[0];
    assert_eq!(p.originals, [Rotor]);
    let budget = (p.metal, p.electronics);
    p.produce(w.tick, &make, 2).unwrap();
    assert!(p.originals.is_empty());
    assert_eq!(p.produce(w.tick, &make, 2), Err("ORIGINAL_REQUIRED"));
    p.produce(
        w.tick,
        &Order {
            job: p.job,
            ..Order::new(Op::CancelJob)
        },
        2,
    )
    .unwrap();
    assert_eq!((p.metal, p.electronics), budget);
    assert_eq!(p.originals, [Rotor]);
    p.produce(w.tick, &make, 2).unwrap();
    for _ in 0..Rotor.spec().make {
        w.tick += 1;
        w.produce()
    }
    let p = &mut w.players[0];
    assert_eq!(p.warehouse.len(), 1);
    assert_eq!(p.produce(w.tick, &make, 2), Err("ORIGINAL_REQUIRED"));
}

#[test]
fn new_batteries_take_120_seconds_and_recovery_rounds_down_at_both_steps() {
    let mut w = World::new(4, 2).unwrap();
    let p = &mut w.players[0];
    p.tier = 2;
    p.metal = 5000;
    p.electronics = 5000;
    p.recycler = Some(Line::default());
    for kind in [Cell, TractionCell] {
        p.produce(0, &Order::new(Op::Make).part(kind), 2).unwrap();
    }
    for _ in 0..(Cell.spec().make + TractionCell.spec().make) {
        w.tick += 1;
        w.produce()
    }
    assert!(w.players[0].warehouse.iter().all(|c| c.watt_hours() == 0));
    for second in 1..120 {
        w.tick = second * HZ;
        power::stock(&mut w)
    }
    assert!(w.players[0].warehouse.iter().all(|c| c.charge < 10000));
    w.tick = 120 * HZ;
    power::stock(&mut w);
    assert_eq!(
        w.players[0]
            .warehouse
            .iter()
            .map(Item::watt_hours)
            .collect::<Vec<_>>(),
        [2200, 8800]
    );
    let mut cpu = Item::new(Cpu, 431);
    for (condition, raw) in [(100, (7, 26)), (48, (5, 15)), (0, (4, 6))] {
        cpu.condition = condition;
        assert_eq!(salvage(&cpu), raw);
    }
    let mut mag = Item::new(AmmoHeavy, 432);
    let full = salvage(&mag);
    mag.rounds = 0;
    assert!(salvage(&mag).0 < full.0 / 4);
    cpu.condition = 100;
    cpu.grams *= 2;
    assert_eq!(salvage(&cpu), (7, 26));
}
