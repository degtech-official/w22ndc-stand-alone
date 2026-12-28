//! A save is a playable match, distinct from the recording in the replay list.
use super::*;

pub(super) fn exercise(s: &mut Session) {
    s.area = Rect::from_min_size(Pos2::ZERO, vec2(960., 600.));
    s.frame(vec![Event::PointerGone]);
    s.capture("positions-menu");
    s.click(("row", 6usize));
    s.page(Page::Saves);
    s.capture("positions-empty");
    s.click("save-first");
    s.page(Page::Create);
    if !s.app.connect.local {
        s.click(("match-type", 1usize));
    }
    s.click(("capacity", 0usize));
    let seed = s.app.connect.seed.clone();
    s.click("connect");
    s.page(Page::Lobby);
    s.click("start");
    s.page(Page::Battle);
    s.wait("terrain", |c| c.scene.as_ref().is_some_and(|r| !r.busy()));
    let worker = s.app.battle.as_ref().unwrap().spawn[0].id;
    let active = |c: &Client| {
        c.battle
            .as_ref()
            .unwrap()
            .harvest
            .enabled(c.view.as_ref().unwrap().unit(worker).unwrap())
    };
    assert!(active(&s.app));
    s.key(Key::G, false);
    s.wait("disable before saving", |c| !active(c));
    s.key(Key::F5, false);
    s.wait("quick save", |c| c.saves.last.is_some());
    let first = s.app.saves.last.clone().unwrap();
    assert!(!first.automatic && !first.online);
    s.key(Key::Escape, false);
    s.page(Page::Pause);
    s.wait("paused", |c| c.paused);
    s.click(("session-speed", 2usize));
    s.wait("set speed", |c| c.rate == 4);
    s.click("resume");
    s.wait("wait for a different tick", |c| {
        c.view.as_ref().unwrap().tick > first.tick + 60
    });
    s.key(Key::Escape, false);
    s.page(Page::Pause);
    s.wait("paused again", |c| c.paused);
    s.capture("positions-pause");
    let before = s.app.view.as_deref().unwrap().clone();
    s.click("pause-save");
    s.click(("text", "slot-name"));
    s.frame(vec![Event::Text("Первый рубеж".into())]);
    assert_eq!(s.app.saves.title, "Первый рубеж");
    s.capture("positions-name");
    s.click("store-save");
    s.wait("manual save", |c| {
        c.saves.last.as_ref().is_some_and(|v| v.key != first.key)
    });
    let last = s.app.saves.last.as_ref().unwrap().clone();
    assert_eq!(last.title, "Первый рубеж");
    assert_eq!(last.tick, before.tick);
    assert!(!s.app.saves.name_open);
    s.click("pause-home");
    s.click("confirm-leave");
    s.page(Page::Home);
    s.click(("row", 6usize));
    s.page(Page::Saves);
    s.wait("two separate saves", |c| c.saves.items.len() == 2);
    s.click(("saved-match", last.key.as_str()));
    s.frame(vec![Event::PointerGone]);
    s.capture("positions-compact");
    s.area = Rect::from_min_size(Pos2::ZERO, vec2(1600., 900.));
    s.idle();
    s.capture("positions-overview");
    s.click("load-save");
    s.page(Page::Battle);
    s.wait("terrain restored", |c| {
        c.scene.as_ref().is_some_and(|r| !r.busy())
    });
    let after = s.app.view.as_deref().unwrap();
    assert_eq!(after.seed, seed);
    assert_eq!(after.tick, before.tick);
    assert_eq!(s.app.rate, 4);
    assert!(s.app.paused && !active(&s.app));
    assert!(!s.app.playing_field());
    assert_eq!(
        serde_json::to_value(&after.units).unwrap(),
        serde_json::to_value(&before.units).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&after.warehouse).unwrap(),
        serde_json::to_value(&before.warehouse).unwrap()
    );
    s.capture("positions-restored");
    // Re-enter from the main menu without restarting the GPU process.
    // Also cover changing the window size while the game is on pause.
    let cycles = env::var("W22_SAVE_CYCLES")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    for n in 0..cycles {
        s.key(Key::Escape, false);
        s.page(Page::Pause);
        s.click("pause-home");
        s.click("confirm-leave");
        s.page(Page::Home);
        s.frame(vec![Event::PointerGone]);
        s.area = Rect::from_min_size(
            Pos2::ZERO,
            if n % 2 == 0 {
                vec2(960., 600.)
            } else {
                vec2(1600., 900.)
            },
        );
        s.idle();
        s.click(("row", 6usize));
        s.page(Page::Saves);
        s.wait("same two slots", |c| c.saves.items.len() == 2);
        s.click(("saved-match", last.key.as_str()));
        s.click("load-save");
        s.page(Page::Battle);
        s.wait("terrain reloaded", |c| {
            c.scene.as_ref().is_some_and(|r| !r.busy())
        });
        assert!(s.app.paused && !active(&s.app));
        assert_eq!(s.app.view.as_deref().unwrap().tick, before.tick);
        s.frame(vec![Event::PointerGone]);
        s.capture(&format!("positions-again-{n}"));
    }
    s.click("resume-position");
    s.wait("playing past save", |c| {
        !c.paused && c.view.as_ref().unwrap().tick > before.tick + 90
    });
    assert!(!active(&s.app));
    s.key(Key::G, false);
    s.wait("harvesting after restart", |c| active(c));
    s.key(Key::Escape, false);
    s.page(Page::Pause);
    s.click("pause-home");
    s.click("confirm-leave");
    s.page(Page::Home);
    eprintln!(
        "Restored training {seed} at {} with speed 4x and the original harvest switch",
        last.tick
    );
}
