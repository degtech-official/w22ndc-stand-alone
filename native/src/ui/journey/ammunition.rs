//! Optional acceptance check on an ordinary training map. Preparation uses
//! the public order queue. Magazine choices and the shot go through egui.
use super::*;
use w22_orders::selection::{Locks, choose};
use w22_protocol::{
    catalog::{Part::*, defaults},
    terrain::on_field,
};

pub(super) fn exercise(s: &mut Session) {
    s.area = Rect::from_min_size(Pos2::ZERO, vec2(1600., 900.));
    s.click(("row", 0usize));
    s.click(("match-type", 1usize));
    s.click(("capacity", 0usize));
    assert_eq!(s.app.connect.seed, "482731");
    s.click("connect");
    s.page(Page::Lobby);
    s.click("start");
    s.page(Page::Battle);
    s.wait("terrain", |c| c.scene.as_ref().is_some_and(|r| !r.busy()));
    s.key(Key::Escape, false);
    s.wait("paused", |c| c.paused);
    s.click(("session-speed", 3usize));
    s.wait("speed", |c| c.rate == 8);
    s.click("resume");
    s.page(Page::Battle);

    let v = s.app.view.as_deref().unwrap();
    let worker = v.units.iter().find(|u| u.component(Manipulator)).unwrap().body.id;
    let eye = v.units.iter().find(|u| u.body.air).unwrap().body.id;
    let goal = on_field(v.home.sx, v.home.sy, 50, -20);
    s.app.order(Order {
        z: Some(24000),
        ..Order::new(Op::Move).one(eye).at(goal)
    });
    for label in [
        "Узел ходовой",
        "Связь и шасси",
        "Детали конвейера",
        "Средний привод",
        "Среднее вооружение",
        "Промышленная № 10",
    ] {
        let v = s.app.view.as_deref().unwrap();
        let pile = v.piles.iter().find(|p| p.label == label && !p.empty).unwrap();
        let trips = v.unit(worker).unwrap().trips;
        let filter = label.starts_with("Промышленная").then_some(vec![AmmoArt]);
        s.app.order(Order {
            repeat: Some(false),
            filter,
            ..Order::new(Op::Collect).one(worker).target(pile.id)
        });
        s.wait(label, |c| {
            let u = c.view.as_ref().unwrap().unit(worker).unwrap();
            u.trips > trips && u.idle() && u.cargo.is_empty()
        });
    }
    let v = s.app.view.as_deref().unwrap();
    let mut plan = defaults()[3].clone();
    plan.parts
        .retain(|p| p.gun().is_none() && !p.ammo() && *p != Manipulator);
    plan.parts.extend([Art, AmmoArt, Manipulator]);
    plan.name = "Артиллерия M".into();
    let order = choose(&plan, &v.warehouse, v.tier, &Locks::new())
        .order(&plan)
        .unwrap();
    s.app.order(order);
    s.wait("gun leaves the workshop", |c| {
        c.view
            .as_ref()
            .unwrap()
            .units
            .iter()
            .any(|u| u.component(Art) && u.idle() && u.body.travel > 9000)
    });
    s.key(Key::Num3, false);
    s.key(Key::Space, false);
    let id = s.app.battle.as_ref().unwrap().selection[0];
    for wanted in 1..=2 {
        let v = s.app.view.as_deref().unwrap();
        let serial = v
            .warehouse
            .iter()
            .filter(|k| k.kind == AmmoArt && k.acceptable())
            .max_by_key(|k| (k.condition, -k.id))
            .unwrap()
            .id;
        assert_eq!(
            v.warehouse
                .iter()
                .filter(|k| k.kind == AmmoArt && k.acceptable())
                .count(),
            3 - wanted
        );
        s.click(("act", 3usize));
        s.click(("serial", 0u8, serial));
        if wanted == 1 {
            s.capture("71-magazine");
            s.click("stock-single")
        } else {
            s.click("confirm-equipment")
        }
        s.wait("verified serial", |c| {
            let v = c.view.as_ref().unwrap();
            let u = v.unit(id).unwrap();
            u.idle()
                && u.cargo.len() == wanted
                && u.cargo.iter().any(|k| k.id == serial)
                && !v.warehouse.iter().any(|k| k.id == serial)
        });
    }
    s.key(Key::Space, false);
    s.idle();
    let row = s
        .ctx
        .read_response(egui::Id::unique(("magazine-info", id)))
        .unwrap()
        .interact_rect;
    s.frame(vec![Event::PointerMoved(row.center())]);
    for _ in 0..3 {
        s.t += 0.7;
        s.idle();
    }
    s.capture("72-reserves");
    let center = s.app.battle.as_ref().unwrap().cam.area.center();
    s.frame(vec![Event::PointerMoved(center)]);
    for _ in 0..3 {
        s.frame(vec![Event::Zoom(0.65)]);
    }
    s.key(Key::A, false);
    let target = s.app.battle.as_ref().unwrap().cam.project(goal, 0);
    s.frame(vec![Event::PointerMoved(target)]);
    s.capture("73-salvo");
    s.at(target, PointerButton::Primary);
    s.wait("ground salvo", |c| {
        c.view.as_ref().unwrap().unit(id).is_some_and(|u| u.shot == 1)
    });
    let g = s.app.view.as_ref().unwrap().unit(id).unwrap();
    assert_eq!(g.rounds(), 5);
    assert_eq!(g.cargo.len(), 2);
    eprintln!(
        "shot tick {} · M {} · carried {} rounds",
        g.body.shot_tick,
        id,
        g.cargo.iter().map(|k| k.rounds).sum::<i64>()
    );
    field_supply(s, worker, id, goal);
}

fn field_supply(s: &mut Session, worker: Id, id: Id, goal: Pos) {
    use w22_protocol::state::TaskKind;
    let v = s.app.view.as_deref().unwrap();
    let post = on_field(v.home.sx, v.home.sy, 30, 27);
    let spare_ids: Vec<_> = v.unit(id).unwrap().cargo.iter().map(|k| k.id).collect();
    for &serial in &spare_ids {
        s.app.order(Order {
            item: serial,
            ..Order::new(Op::Handoff).one(id).target(worker)
        });
        s.wait("hand over spare to carrier", |c| {
            let v = c.view.as_ref().unwrap();
            v.unit(id).unwrap().idle() && v.unit(worker).unwrap().cargo.iter().any(|k| k.id == serial)
        });
    }
    let next = s
        .app
        .view
        .as_ref()
        .unwrap()
        .unit(worker)
        .unwrap()
        .cargo
        .iter()
        .filter(|m| spare_ids.contains(&m.id))
        .max_by_key(|m| (m.rounds, m.condition, std::cmp::Reverse(m.id)))
        .unwrap()
        .id;
    // The line from the workshop crosses the stopped carrier. The order
    // must pass it on its own, without a test-only intermediate waypoint.
    let begin = s.app.view.as_ref().unwrap().tick;
    s.app.order(Order::new(Op::Move).one(id).at(post));
    s.wait("set up firing position", |c| {
        let u = c.view.as_ref().unwrap().unit(id).unwrap();
        assert!(
            c.view.as_ref().unwrap().tick - begin < 3600,
            "gun at {:?}, waiting {:?}, queue {:?}",
            u.body.at,
            u.blocked,
            u.queue
        );
        u.idle() && u.body.at.dist(post) < 2600
    });
    for shot in 2..=6 {
        s.app.order(Order::new(Op::Salvo).one(id).at(goal));
        s.wait("empty mounted magazine", |c| {
            let u = c.view.as_ref().unwrap().unit(id).unwrap();
            u.shot == shot && !u.has(TaskKind::Salvo)
        });
    }
    s.key(Key::Num3, false);
    s.key(Key::Space, false);
    s.key(Key::Num1, false);
    s.idle();
    let b = s.app.battle.as_ref().unwrap();
    assert_eq!(b.selection, [worker]);
    let gun = s.app.view.as_ref().unwrap().unit(id).unwrap();
    assert_eq!(gun.rounds(), 0);
    let aim = b.cam.project(gun.body.at, gun.body.height / 2);
    s.frame(vec![Event::PointerMoved(aim)]);
    s.capture("74-supply");
    s.at(aim, PointerButton::Secondary);
    assert_eq!(s.app.battle.as_ref().unwrap().target.unwrap().2, Op::Supply);
    s.wait("fit chosen magazine", |c| {
        let u = c.view.as_ref().unwrap().unit(id).unwrap();
        u.rounds() == 6 && u.mag == next
    });
    let v = s.app.view.as_ref().unwrap();
    let worker = v.unit(worker).unwrap();
    assert_eq!(worker.cargo.len(), 1);
    assert!(spare_ids.contains(&worker.cargo[0].id) && worker.cargo[0].id != next);
    assert!(!v.warehouse.iter().any(|k| spare_ids.contains(&k.id)));
    assert_eq!(s.app.battle.as_ref().unwrap().selection, [worker.body.id]);
    eprintln!("fitted {} by right click · reserve {}", next, worker.cargo[0].id);
    s.key(Key::Num3, false);
    s.key(Key::Space, false);
    s.idle();
    s.capture("75-resupplied");
}
