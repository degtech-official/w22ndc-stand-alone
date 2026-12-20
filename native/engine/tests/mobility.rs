use w22_core::{
    protocol::{
        catalog::{Hull, Item, Part, defaults},
        math::*,
        orders::*,
        state::*,
    },
    space::{can_move, legal},
    world::World,
};

#[test]
fn the_drawbar_is_articulated_and_the_load_blocks_other_vehicles() {
    let mut w = World::new(871, 2).unwrap();
    let at = w.players[0].center.at.offset(0, -20000);
    let load = Item {
        tow: true,
        ..Item::new(Part::HullM, 811)
    };
    let u = &mut w.units[0];
    let id = u.body.id;
    u.body.at = at;
    u.body.heading = 0;
    u.body.trailer = Some(Trailer {
        kind: load.kind,
        at: at.offset(-u.body.radius - 3150, 0),
        heading: 0,
    });
    u.cargo.push(load);
    let mut other = w.units[2].body;
    other.at = w.units[0].body.trailer.unwrap().at.offset(0, 4800);
    assert!(!can_move(
        other,
        w.units[0].body.trailer.unwrap().at,
        &w.field.blocks,
        &[w.units[0].body]
    ));
    w.submit(0, &Order::new(Op::Move).one(id).at(at.offset(0, -12000)))
        .unwrap();
    let mut steered = false;
    let mut last_velocity = 0;
    for _ in 0..440 {
        w.step();
        let vehicle = w.unit(id).unwrap();
        let b = vehicle.body;
        let t = b.trailer.unwrap();
        let hinge = offset_at(b.at, b.heading, -b.radius);
        assert!(hinge.dist(t.at).abs_diff(3150) < 5);
        let d = delta(b.heading, t.heading).abs();
        steered |= d > 2000;
        assert!(d <= 6850);
        let speed = vehicle.systems.velocity;
        assert!(speed <= last_velocity + 134);
        last_velocity = speed;
    }
    assert!(steered);
    assert!(w.unit(id).unwrap().body.at.dist(at.offset(0, -12000)) < 50);
    let old = w.unit(id).unwrap().body.trailer.unwrap().at;
    w.submit(
        0,
        &Order {
            item: load.id,
            ..Order::new(Op::DropCargo).one(id)
        },
    )
    .unwrap();
    w.step();
    assert!(w.unit(id).unwrap().body.trailer.is_none());
    let pile = w.piles.last().unwrap();
    assert_eq!(pile.at, old);
    assert_eq!(pile.items(), &[Item { tow: false, ..load }]);
}

#[test]
fn the_l_chassis_climbs_a_low_shelf_but_cannot_pass_a_wall() {
    let mut w = World::new(872, 2).unwrap();
    let rock = w.field.map.rocks.iter().find(|r| r.h == 2000).cloned().unwrap();
    let wall = w.field.map.rocks.iter().find(|r| r.h == 9000).unwrap();
    let r = Hull::L.spec().radius;
    assert!(!legal(rock.at, r, &w.field.blocks));
    assert!(legal(rock.at, r, &w.field.large));
    assert!(!legal(wall.at, r, &w.field.large));
    let p = &mut w.players[0];
    p.center.at = rock.at.offset(-26000, -17000);
    let kit = p.allocate(&defaults()[4].parts);
    let u = p.create_unit(kit, rock.at.offset(-10000, 0), 0, "Штурм").unwrap();
    let id = u.body.id;
    w.units.insert(2, u);
    w.observe();
    w.submit(0, &Order::new(Op::Move).one(id).at(rock.at.offset(10000, 0)))
        .unwrap();
    let mut highest = 0;
    for _ in 0..650 {
        w.step();
        highest = highest.max(w.unit(id).unwrap().body.lift);
    }
    let b = w.unit(id).unwrap().body;
    assert_eq!(highest, 2000);
    assert_eq!(b.lift, 0);
    assert!(b.at.dist(rock.at.offset(10000, 0)) < 20);
}
