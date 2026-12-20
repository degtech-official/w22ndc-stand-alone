use w22_core::{
    protocol::{
        catalog::{Part, defaults},
        orders::{Op, Order},
        state::*,
    },
    world::World,
};

#[test]
fn only_online_locators_extend_reach_and_loss_freezes_telemetry() {
    let mut w = World::new(724, 2).unwrap();
    let base = w.players[0].center.at;
    let unit = w.units[0].body.id;
    let relay = w.units[1].body.id;
    w.units[1].body.at = base.offset(62000, 0);
    w.units[0].body.at = base.offset(108000, 0);
    w.observe();
    assert_eq!(w.unit(unit).unwrap().relay, relay);
    let params = defaults()[1].clone();
    let parts = w.players[0].allocate(&params.parts);
    let extra = w.players[0]
        .create_unit(parts, base.offset(137000, 0), 0, &params.name)
        .unwrap();
    let id = extra.body.id;
    w.units.insert(2, extra);
    w.observe();
    assert!(!w.unit(id).unwrap().linked);
    w.units[1]
        .parts
        .iter_mut()
        .find(|k| k.kind == Part::Locator)
        .unwrap()
        .condition = 0;
    w.observe();
    assert!(!w.unit(unit).unwrap().linked);
    let old = w.view(0).unit(unit).unwrap().body.at;
    w.units[0].body.at = old.offset(2000, 0);
    w.observe();
    assert_eq!(w.view(0).unit(unit).unwrap().body.at, old);
    assert_eq!(
        w.submit(0, &Order::new(Op::Move).one(unit).at(base)),
        Err("RADIO")
    );
    w.units[1]
        .parts
        .iter_mut()
        .find(|k| k.kind == Part::Locator)
        .unwrap()
        .condition = 100;
    w.observe();
    assert!(w.view(0).unit(unit).unwrap().linked);
    assert_ne!(w.view(0).unit(unit).unwrap().body.at, old);
}

#[test]
fn altitude_is_absolute_and_relay_stops_descent_at_the_required_height() {
    let mut w = World::new(84, 2).unwrap();
    let id = w.units[1].body.id;
    let at = w.units[1].body.at;
    let order = |point, height| Order {
        z: Some(height),
        ..Order::new(Op::Move).one(id).at(point)
    };
    assert!(order(at, 24001).check().is_err());
    w.submit(0, &order(at, 14000)).unwrap();
    for _ in 0..100 {
        w.step()
    }
    let u = w.unit(id).unwrap();
    assert_eq!((u.altitude, u.body.lift), (14000, 6000));
    let out = w.players[0].center.at.offset(60000, 0);
    w.units[1].body.at = out;
    w.units[1].body.lift = 16000;
    w.observe();
    w.submit(0, &order(out, 9000)).unwrap();
    for _ in 0..150 {
        w.step()
    }
    let u = w.unit(id).unwrap();
    assert_eq!(u.link_floor, 16150);
    assert!(u.linked && u.altitude >= 16000);
    assert_eq!(u.relay, w.players[0].center.id);
    let at = w.players[0].center.at.offset(32000, 0);
    let parts = w.players[0].allocate(&defaults()[3].parts);
    let node = w.players[0].create_unit(parts, at, 0, "Связь").unwrap();
    let relay = node.body.id;
    w.units.insert(2, node);
    w.observe();
    for _ in 0..120 {
        w.step()
    }
    let u = w.unit(id).unwrap();
    assert_eq!(u.altitude, 16150);
    assert_eq!(u.link_floor, 0);
    assert!(w.players[0].log.iter().any(|e| e.code == "LINK_FLOOR"));
    w.submit(0, &order(out, 9000)).unwrap();
    for _ in 0..110 {
        w.step()
    }
    let u = w.unit(id).unwrap();
    assert_eq!(u.relay, relay);
    assert_eq!(u.altitude, 9000);
}

#[test]
fn spent_aircraft_crashes_once_and_its_flight_plan_never_resumes() {
    let mut w = World::new(66, 2).unwrap();
    let id = w.units[1].body.id;
    w.units[1]
        .parts
        .iter_mut()
        .find(|k| k.kind == Part::Cell)
        .unwrap()
        .charge = 0;
    w22_core::power::balance(&mut w.units[1]);
    let n = w.piles.len();
    w.step();
    assert!(w.unit(id).unwrap().falling > 0);
    for _ in 0..240 {
        w.step()
    }
    assert!(w.unit(id).is_none());
    assert_eq!(w.players[0].stats.lost, 1);
    assert_eq!(w.players[0].stats.kills, 0);
    assert_eq!(w.piles.len(), n + 1);
    assert_eq!(w.piles.last().unwrap().zone, Zone::Salvage);
}
