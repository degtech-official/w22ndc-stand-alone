//! Exercise the inventory on a live delivery, then feed the desktop a
//! recorded-style stale contact. Mouse input alone dismisses the marker.
use super::*;
use w22_protocol::{math::HZ, state::Contact};

pub(super) fn exercise(s: &mut Session) {
    assert!(s.app.request(Request::Local {
        name: "Север".into(),
        seed: "482731".into(),
        count: 2
    }));
    s.page(Page::Lobby);
    s.click("start");
    s.page(Page::Battle);
    s.wait("terrain", |c| c.scene.as_ref().is_some_and(|r| !r.busy()));
    s.key(Key::Escape, false);
    s.page(Page::Pause);
    s.wait("paused", |c| c.paused);
    s.click(("session-speed", 3usize));
    s.wait("speed", |c| c.rate == 8);
    s.click("resume");
    s.page(Page::Battle);
    s.wait("stock", |c| {
        c.view.as_ref().is_some_and(|v| !v.warehouse.is_empty())
    });
    s.key(Key::B, false);
    s.page(Page::Workshop);
    s.click(("worktab", 1usize));
    for (width, height, label) in [
        (1600., 900., "inventory-purpose"),
        (960., 600., "inventory-small"),
    ] {
        s.area = Rect::from_min_size(Pos2::ZERO, vec2(width, height));
        s.frame(vec![Event::PointerGone]);
        s.idle();
        let row = s
            .ctx
            .read_response(egui::Id::unique(("inventory", 0usize)))
            .unwrap()
            .interact_rect;
        let pos = pos2(row.left() + row.width() * 0.22, row.center().y);
        s.frame(vec![Event::PointerMoved(pos)]);
        s.t += 0.85;
        s.idle();
        assert!(
            s.ctx
                .read_response(egui::Id::unique(("inventory", 0usize)))
                .unwrap()
                .hovered()
        );
        s.t += 0.3;
        s.capture(label);
    }
    s.click("editor-close");
    s.page(Page::Battle);
    // Keep input and renderer live while the test supplies observation frames.
    drop(s.app.bridge.take());
    s.app.incoming(Response::State {
        paused: false,
        waiting: vec![],
        rate: 1,
    });
    let mut v = s.app.view.clone().unwrap();
    let mut body = v.units[0].body;
    body.id = 1_000_001;
    body.side = 1;
    body.paint = 1;
    body.lift = 0;
    body.at = v.center.at.offset(16_000, 20_000);
    v.contacts.push(Contact {
        body,
        loading: None,
        modules: vec![],
        installed: vec![],
        secondary: vec![],
        wagons: vec![],
        visible: false,
        seen: v.tick - 15 * HZ,
    });
    s.app.incoming(Response::Frame { view: v.clone() });
    let cam = &mut s.app.battle.as_mut().unwrap().cam;
    cam.follow = None;
    cam.set(body.at, 48_000.);
    s.frame(vec![Event::PointerGone]);
    s.idle();
    let at = s.app.battle.as_ref().unwrap().cam.project(body.at, 0);
    let read = |s: &mut Session| {
        s.frame(vec![Event::PointerMoved(at)]);
        s.idle();
        s.app.battle.as_ref().unwrap().hover == Some(battle::Focus::Contact(body.id))
    };
    assert!(read(s));
    s.capture("sighting-time");
    s.frame(vec![Event::PointerGone]);
    assert!(!read(s));
    s.capture("sighting-read");
    assert!(s.app.view.as_ref().unwrap().contact(body.id).is_some());
    s.frame(vec![Event::PointerGone]);
    v.contacts.last_mut().unwrap().seen += HZ;
    v.tick += HZ;
    s.app.incoming(Response::Frame { view: v.clone() });
    s.idle();
    let mini = s
        .ctx
        .read_response(egui::Id::unique("mini"))
        .unwrap()
        .interact_rect;
    let mark = crate::scene::camera::mini(mini, body.at);
    s.frame(vec![Event::PointerMoved(mark)]);
    s.idle();
    s.frame(vec![Event::PointerGone]);
    assert!(!read(s));
    s.frame(vec![Event::PointerGone]);
    v.contacts.last_mut().unwrap().seen += HZ;
    v.tick += HZ;
    s.app.incoming(Response::Frame { view: v });
    assert!(read(s), "a fresh report must appear again");
}
