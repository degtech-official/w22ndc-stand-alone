//! Exercise the inventory on a live delivery, then feed the desktop a
//! recorded-style stale contact. Mouse input alone dismisses the marker.
use super::*;
use egui::Vec2;
use w22_protocol::{math::HZ, state::Contact};

pub(super) fn exercise(s: &mut Session) {
    assert!(s.app.request(Request::Local {
        name: "Север".into(),
        seed: "482731".into(),
        count: 2
    }));
    s.page(Page::Lobby);
    assert!(!s.app.playing_field());
    s.click("start");
    s.page(Page::Battle);
    s.wait("terrain", |c| c.scene.as_ref().is_some_and(|r| !r.busy()));
    assert!(s.app.playing_field());
    s.key(Key::Escape, false);
    s.page(Page::Pause);
    assert!(!s.app.playing_field());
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
    assert!(!s.app.playing_field());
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
    battle::check_selection(s.app.view.as_deref().unwrap());
    screen_navigation(s);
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

fn screen_navigation(s: &mut Session) {
    let v = s.app.view.as_deref().unwrap();
    let delivery = v.log.iter().rev().find(|e| e.code == "DELIVERED").unwrap();
    let (entry, id) = (delivery.id, delivery.object);
    assert!(v.unit(id).is_some());
    let card = |s: &Session| s.ctx.read_response(egui::Id::unique("event-card")).is_some();
    let initial = s.app.profile.edge;
    for (width, height, density) in [(1280., 720., 2.), (960., 600., 1.)] {
        s.area = Rect::from_min_size(Pos2::ZERO, vec2(width, height));
        s.density = density;
        s.mac_mouse = Some(crate::window::MacMouse::new(s.area, density));
        s.frame(vec![Event::PointerGone]);
        s.idle();
        let cam = &mut s.app.battle.as_mut().unwrap().cam;
        cam.follow = None;
        cam.set(Pos::default(), 48_000.);
        let field = cam.area;
        let pos = |s: &Session| s.app.battle.as_ref().unwrap().cam.at;
        let screen = s.area;
        s.app.profile.edge = false;
        s.frame(vec![Event::PointerMoved(screen.left_center() + Vec2::X)]);
        s.idle();
        assert_eq!(pos(s), Pos::default());
        s.app.profile.edge = true;
        // The map's internal seams no longer pan, even on high DPI displays.
        for point in [field.center_top() + Vec2::Y, field.center_bottom() - Vec2::Y] {
            s.frame(vec![Event::PointerMoved(point)]);
            s.idle();
            assert_eq!(pos(s), Pos::default());
        }
        let x = Vec2::X;
        let y = Vec2::Y;
        for (pt, dx, dy) in [
            (screen.center_top() + y, 0, -1),
            (screen.center_bottom() - y, 0, 1),
            (screen.left_center() + x, -1, 0),
            (screen.right_center() - x, 1, 0),
            (screen.left_bottom() + x - y, -1, 1),
            (screen.right_top() - x + y, 1, -1),
        ] {
            let from = pos(s);
            // Push past the screen by a full neighbouring display.
            let pt = s
                .mac_mouse
                .as_mut()
                .unwrap()
                .move_to(pt + vec2(dx as f32 * width, dy as f32 * height));
            assert!(screen.contains(pt));
            s.frame(vec![Event::PointerMoved(pt)]);
            s.idle();
            let to = pos(s);
            assert_eq!(
                ((to.x - from.x).signum(), (to.y - from.y).signum()),
                (dx, dy),
                "{pt:?}"
            );
        }
        s.frame(vec![Event::PointerGone]);
        let stopped = pos(s);
        s.idle();
        assert_eq!(pos(s), stopped);
        s.key(Key::Num1, false);
        s.key(Key::Space, false);
        s.frame(vec![Event::PointerGone]);
        assert!(!card(s));
        let button = |n: usize| {
            s.ctx
                .read_response(egui::Id::unique(("view", n)))
                .unwrap()
                .interact_rect
        };
        let (pin, events) = (button(6), button(7));
        assert!(pin.bottom() < events.top() && (pin.center().x - events.center().x).abs() < 0.1);
        s.capture(if density > 1. { "edge-hud" } else { "edge-small" });
        if density > 1. {
            let point = s
                .mac_mouse
                .as_mut()
                .unwrap()
                .move_to(field.center() - vec2(130., 80.));
            s.frame(vec![Event::PointerMoved(point)]);
            s.capture("pointer-arrow");
            assert!(s.app.battle.as_ref().unwrap().mode.is_none());
            s.key(Key::M, false);
            s.frame(vec![Event::PointerMoved(point)]);
            assert_eq!(s.app.battle.as_ref().unwrap().mode, Some(Op::Move));
            s.capture("pointer-move");
            s.key(Key::Escape, false);
            s.page(Page::Battle);
            s.idle();
        }
        // The group shortcut already selected this collector. Click clear
        // ground first so only a new hit can satisfy the selection check.
        let empty = s
            .mac_mouse
            .as_mut()
            .unwrap()
            .move_to(field.center() + vec2(165., -57.));
        s.at(empty, PointerButton::Primary);
        assert!(s.app.battle.as_ref().unwrap().hover.is_none());
        assert!(s.app.battle.as_ref().unwrap().selection.is_empty());
        let body = s.app.view.as_deref().unwrap().unit(id).unwrap().body;
        let over = s
            .app
            .battle
            .as_ref()
            .unwrap()
            .cam
            .project(body.at, body.lift + body.height / 2);
        let point = s.mac_mouse.as_mut().unwrap().move_to(over);
        s.frame(vec![Event::PointerMoved(point)]);
        s.idle();
        assert_eq!(
            s.app.battle.as_ref().unwrap().hover,
            Some(battle::Focus::Unit(id))
        );
        s.capture(if density > 1. {
            "pointer-hover"
        } else {
            "pointer-hover-small"
        });
        s.at(point, PointerButton::Primary);
        assert_eq!(s.app.battle.as_ref().unwrap().selection, [id]);
        assert!(s.app.battle.as_ref().unwrap().mode.is_none());
        // Open the real Events control after leaving the unit.
        let hit = s.mac_mouse.as_mut().unwrap().move_to(events.center());
        s.frame(vec![Event::PointerMoved(hit)]);
        s.capture(if density > 1. {
            "pointer-retina"
        } else {
            "pointer-standard"
        });
        s.at(hit, PointerButton::Primary);
        assert!(card(s));
        s.mac_mouse = None;
        s.frame(vec![Event::PointerGone]);
        s.capture(if density > 1. { "event-log" } else { "event-small" });
        s.key(Key::Escape, false);
        s.page(Page::Battle);
        s.idle();
        assert!(!card(s));
        s.click(("view", 7usize));
        s.click("events-close");
        s.idle();
        assert!(!card(s));
        s.click(("view", 7usize));
        s.click(("event", entry));
        s.idle();
        assert!(!card(s));
        assert_eq!(s.app.battle.as_ref().unwrap().selection, [id]);
    }
    s.app.profile.edge = initial;
    s.frame(vec![Event::PointerGone]);
}
