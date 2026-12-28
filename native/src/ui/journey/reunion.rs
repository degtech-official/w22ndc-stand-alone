//! Exercise proposal, refusal, consent, disk reload and changed host through
//! two independent desktop clients with their own temporary profiles.
use super::{duel::type_into, *};
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;

fn free_port() -> u16 {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn field(s: &mut Session, creates: bool, side: usize, since: Option<i64>) {
    s.wait("both players joined", |c| {
        c.room.as_ref().is_some_and(|r| r.checked && r.members.len() == 2)
    });
    let r = s.app.room.as_ref().unwrap();
    assert_eq!(r.local, side);
    assert_eq!(r.continuation.as_ref().map(|g| g.tick), since);
    if since.is_some() {
        assert_eq!(r.names(), ["Север", "Юг"]);
        assert!(r.invitations.is_none());
        if !creates {
            s.capture("positions-team");
        }
    }
    s.click("ready");
    if creates {
        s.wait("both players confirmed", |c| {
            c.room.as_ref().is_some_and(|r| r.can_start)
        });
        s.click("start");
    }
    s.wait("field", |c| {
        c.page == Page::Battle
            && c.scene.as_ref().is_some_and(|scene| !scene.busy())
            && c.view.as_ref().is_some_and(|v| v.tick > since.unwrap_or(0) + 18)
    });
    assert_eq!(s.app.view.as_ref().unwrap().side, side);
}

fn leave(s: &mut Session) {
    s.key(Key::Escape, false);
    s.page(Page::Pause);
    s.click("pause-home");
    s.click("confirm-leave");
    s.wait("left match", |c| c.page == Page::Home);
}
fn finish(s: &mut Session) {
    s.wait("opponent left", |c| c.page == Page::Results);
    s.click("main-after");
    s.wait("back to menu", |c| c.page == Page::Home);
}
fn stored(s: &mut Session) -> i64 {
    s.wait("own copy", |c| c.saves.last.as_ref().is_some_and(|i| i.online));
    let info = s.app.saves.last.as_ref().unwrap();
    assert_eq!(info.title, "Контрудар");
    assert_eq!(info.participants, 2);
    info.tick
}
fn reopen(s: &mut Session, tick: i64, port: u16, creates: bool) {
    s.click(("row", 6usize));
    s.page(Page::Saves);
    s.wait("network file", |c| !c.saves.items.is_empty());
    assert_eq!(
        s.app.saves.items.len(),
        1,
        "a declined proposal should leave no file"
    );
    assert_eq!(s.app.saves.items[0].tick, tick);
    if !creates {
        s.click(("restore-mode", 1usize));
        type_into(s, "restore-ip", "127.0.0.1");
    }
    type_into(s, "restore-port", &port.to_string());
    if !creates {
        s.capture("positions-join");
    }
    s.click("load-save");
    s.wait("reopened room", |c| c.page == Page::Lobby);
}

fn guest(s: &mut Session, port: u16, barrier: &Path) {
    s.click(("row", 1usize));
    type_into(s, "guest", "Юг");
    type_into(s, "peer", &format!("127.0.0.1:{port}"));
    s.click("connect");
    field(s, false, 1, None);
    fs::write(barrier.join("in"), []).unwrap();
    s.wait("first proposal", |c| {
        c.saves.pending.as_ref().is_some_and(|p| !p.voted)
    });
    let first = s.app.saves.pending.as_ref().unwrap().id.clone();
    s.click(("save-vote", &first, 0usize));
    s.wait("second proposal", |c| {
        c.saves
            .pending
            .as_ref()
            .is_some_and(|p| !p.voted && first != p.id && p.approved == 1)
    });
    s.frame(vec![Event::PointerGone]);
    assert!(!s.app.toast.as_ref().is_some_and(|t| t.cancelled_vote));
    s.capture("positions-vote");
    let accepted = s.app.saves.pending.as_ref().unwrap().id.clone();
    s.click(("save-vote", &accepted, 1usize));
    let saved = stored(s);
    fs::write(barrier.join("saved"), []).unwrap();
    finish(s);
    let next = free_port();
    reopen(s, saved, next, true);
    fs::write(barrier.join("next"), next.to_string()).unwrap();
    field(s, true, 1, Some(saved));
    s.wait("both back", |_| barrier.join("back").is_file());
    leave(s);
}

pub(super) fn exercise(s: &mut Session) {
    assert!(s.app.online, "requires a release-approved core");
    if let Some(dir) = env::var_os("W22_REUNION_FLAGS") {
        return guest(
            s,
            env::var("W22_REUNION_PORT").unwrap().parse().unwrap(),
            Path::new(&dir),
        );
    }
    let dir = tempfile::tempdir().unwrap();
    let barrier = dir.path();
    let port = free_port();
    s.click(("row", 0usize));
    s.click(("match-type", 0usize));
    s.click(("capacity", 0usize));
    type_into(s, "port-local", &port.to_string());
    s.click("connect");
    s.page(Page::Lobby);
    let mut guest = Command::new(env::current_exe().unwrap())
        .env_remove("W22_CONTROL_SESSION")
        .env("W22_RELEASE_CORE", bridge::core_path().unwrap())
        .env("W22_REUNION_FLAGS", barrier)
        .env("W22_REUNION_PORT", port.to_string())
        .args([
            "--ignored",
            "--exact",
            "ui::journey::player_controls",
            "--nocapture",
        ])
        .spawn()
        .unwrap();
    field(s, true, 0, None);
    s.wait("guest watching", |_| barrier.join("in").is_file());
    s.click(("act", 6usize));
    let off = |c: &Client| {
        let v = c.view.as_ref().unwrap();
        !c.battle.as_ref().unwrap().harvest.enabled(&v.units[0])
    };
    s.wait("switch disabled", off);
    s.key(Key::F5, false);
    s.wait("refusal", |c| {
        c.saves.pending.is_none() && !c.saves.writing && c.toast.as_ref().is_some_and(|t| t.cancelled_vote)
    });
    assert!(s.app.saves.last.is_none());
    s.key(Key::Escape, false);
    s.page(Page::Pause);
    s.click("pause-save");
    type_into(s, "slot-name", "Контрудар");
    s.click("store-save");
    s.click("resume");
    let saved = stored(s);
    s.wait("both copies", |_| barrier.join("saved").is_file());
    leave(s);
    s.wait("former guest is hosting", |_| barrier.join("next").is_file());
    let next = fs::read_to_string(barrier.join("next")).unwrap().parse().unwrap();
    reopen(s, saved, next, false);
    field(s, false, 0, Some(saved));
    assert!(off(&s.app));
    fs::write(barrier.join("back"), []).unwrap();
    finish(s);
    assert!(guest.wait().unwrap().success());
    eprintln!("Restored both players at {saved} under a new host, including the shared harvest setting");
}
