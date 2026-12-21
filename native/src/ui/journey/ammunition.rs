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
}
