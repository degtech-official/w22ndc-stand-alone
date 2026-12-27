//! Real training session. No fixtures and no changes to the game clock beyond
//! the speed control that is also available to the player.
use super::*;
use w22_orders::{
    guidance,
    selection::{Locks, choose},
};
use w22_protocol::math::HZ;

fn elapsed(s: &mut Session, seconds: i64) {
    let end = seconds * HZ;
    let start = Instant::now();
    loop {
        s.idle();
        let v = s.app.view.as_deref().unwrap();
        assert!(
            start.elapsed().as_secs() < 240 && v.finished.is_none(),
            "waiting for {seconds} at {} {:?}",
            v.tick,
            s.app.page
        );
        if v.tick >= end {
            break;
        }
    }
}
fn order(s: &mut Session, project: &str) {
    s.page(Page::Workshop);
    assert!(s.ctx.read_response(egui::Id::unique("build-once")).is_some());
    let b = s.app.editor.as_ref().unwrap().project().clone();
    assert_eq!(b.id, project);
    let n = s.app.view.as_ref().unwrap().stats.built;
    s.wait("parts", |c| {
        let v = c.view.as_ref().unwrap();
        choose(&b, &v.warehouse, v.tier, &Locks::new()).order(&b).is_ok()
    });
    s.click("build-once");
    s.wait("built through workshop", |c| {
        c.view.as_ref().unwrap().stats.built > n
    });
}

pub(super) fn exercise(s: &mut Session) {
    s.area = Rect::from_min_size(Pos2::ZERO, vec2(1366., 768.));
    s.click(("row", 0usize));
    s.page(Page::Create);
    s.click(("match-type", 1usize));
    s.click(("capacity", 0usize));
    s.click("connect");
    s.page(Page::Lobby);
    assert_eq!(s.app.room.as_ref().unwrap().seed, "482731");
    s.click(("spawn", 2usize));
    s.wait("start location", |c| {
        c.room.as_ref().unwrap().deployment.corners[0] == 2
    });
    s.click(("color", 3usize));
    s.wait("independent colour", |c| {
        c.room.as_ref().unwrap().deployment.colors[0] == 3
    });
    s.capture("69-placement");
    s.click(("spawn", 0usize));
    s.wait("restore start", |c| {
        c.room.as_ref().unwrap().deployment.corners[0] == 0
    });
    s.click(("color", 0usize));
    s.wait("restore colour", |c| {
        c.room.as_ref().unwrap().deployment.standard()
    });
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
    let widget = |s: &Session, id: &str| s.ctx.read_response(egui::Id::unique(id)).is_some();
    elapsed(s, 100);
    assert!(!widget(s, "brief-fold"));
    elapsed(s, 181);
    s.wait("three complete trips", |c| {
        c.view.as_ref().unwrap().stats.cycles >= 3
    });
    s.capture("70-escort");
    s.click("brief-fold");
    assert!(!widget(s, "brief-action"));
    s.click("brief-fold");
    s.click("brief-next");
    let selection = s.app.battle.as_ref().unwrap().selection.clone();
    s.click("brief-view");
    assert!(s.app.battle.as_ref().unwrap().cam.icons);
    assert_eq!(selection, s.app.battle.as_ref().unwrap().selection);
    assert!(
        s.app
            .view
            .as_ref()
            .unwrap()
            .units
            .iter()
            .all(|u| !u.body.air || u.idle())
    );
    s.capture("71-route");
    s.click("brief-view");
    s.click("brief-next");
    s.click("brief-action");
    order(s, "LIGHT");
    s.click("editor-close");
    s.page(Page::Battle);
    elapsed(s, 245);
    s.click("brief-action");
    for _ in 0..3 {
        order(s, "SCOUT");
    }
    s.click("editor-close");
    s.page(Page::Battle);
    s.wait("four available posts", |c| {
        guidance::dispatch(c.view.as_ref().unwrap(), Pos::default()).len() == 4
    });
    s.click("brief-view");
    s.capture("72-ready");
    s.click("brief-dispatch");
    s.wait("radio screen", |c| {
        c.view
            .as_ref()
            .unwrap()
            .units
            .iter()
            .filter(|u| {
                u.body.air
                    && u.body.weapon.is_none()
                    && u.body.at.dist(c.view.as_ref().unwrap().home.at) > 36000
            })
            .count()
            >= 3
    });
    s.capture("73-deploy");
    s.wait("visible contact", |c| {
        c.view.as_ref().unwrap().contacts.iter().any(|e| e.visible)
    });
    s.click("brief-view");
    s.capture("74-contact");
    let start = Instant::now();
    while s.app.view.as_ref().unwrap().center.hp == w22_protocol::state::CENTER_HP {
        s.idle();
        let v = s.app.view.as_ref().unwrap();
        assert!(
            start.elapsed().as_secs() < 260 && v.tick <= HZ * 1700,
            "no breach at {}",
            v.tick
        );
    }
    s.click("brief-view");
    s.capture("75-defense");
    s.area = Rect::from_min_size(Pos2::ZERO, vec2(960., 600.));
    s.capture("76-compact");
    let outcome = s.app.view.as_ref().unwrap();
    eprintln!(
        "Training targets t={} stock={} built={} hp={} visible={}",
        outcome.tick,
        outcome.stats.gathered,
        outcome.stats.built,
        outcome.center.hp,
        outcome.contacts.iter().filter(|c| c.visible).count()
    );
    // Theme changes during an attack must preserve the team's paint and the selection.
    let paint = outcome.center.paint;
    let selection = s.app.battle.as_ref().unwrap().selection.clone();
    s.click("game-menu");
    s.page(Page::Pause);
    s.click("top-theme");
    s.click("resume");
    s.page(Page::Battle);
    assert!(s.app.profile.light);
    assert_eq!(paint, s.app.view.as_ref().unwrap().center.paint);
    assert_eq!(selection, s.app.battle.as_ref().unwrap().selection);
    s.capture("76-compact-light");
    s.area = Rect::from_min_size(Pos2::ZERO, vec2(1366., 768.));
    s.capture("75-defense-light");
    // Review a populated warehouse, including item condition, after several trips.
    for light in [true, false] {
        if !light {
            s.click("game-menu");
            s.page(Page::Pause);
            s.click("top-theme");
            s.click("resume");
            s.page(Page::Battle);
        }
        s.key(Key::B, false);
        s.page(Page::Workshop);
        s.click(("worktab", 1usize));
        s.frame(vec![Event::PointerGone]);
        s.capture(if light { "77-stock-light" } else { "77-stock" });
        s.click("editor-close");
        s.page(Page::Battle);
    }
}
