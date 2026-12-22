//! Four isolated desktop clients and four approved cores. Rendezvous files
//! only pace the clicks, so even a slower renderer can observe each change.
use super::duel::type_into;
use super::*;
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;

fn ready(s: &mut Session) {
    s.wait("team of four", |c| {
        c.room
            .as_ref()
            .is_some_and(|r| r.checked && r.members.len() == 4 && r.sides() == 2)
    });
}

fn field(s: &mut Session) {
    s.wait("playing", |c| {
        c.page == Page::Battle && c.scene.as_ref().is_some_and(|r| !r.busy())
    });
}

fn toggle(c: &Client) -> bool {
    let v = c.view.as_ref().unwrap();
    let worker = &v.units[0];
    assert!(worker.component(Part::Manipulator));
    c.battle.as_ref().unwrap().harvest.enabled(worker)
}

fn votes(c: &Client) -> usize {
    c.view.as_ref().unwrap().crew.as_ref().unwrap().votes()
}

fn leave(s: &mut Session) {
    if s.app.page == Page::Battle {
        s.key(Key::Escape, false);
    }
    s.page(Page::Pause);
    s.click("pause-home");
    s.click("confirm-leave");
    s.wait("back to menu", |c| c.page == Page::Home);
}

fn ally(s: &mut Session, barrier: &Path) {
    s.wait("shared switch off", |c| !toggle(c));
    s.wait("observer saw off", |_| barrier.join("off").is_file());
    s.key(Key::G, false);
    s.wait("my switch on", toggle);
    s.key(Key::Escape, false);
    s.page(Page::Pause);
    assert!(!s.app.paused);
    s.click("surrender");
    s.click("confirm-leave");
    s.wait("voted", |c| votes(c) == 1);
    assert!(s.app.view.as_ref().unwrap().crew.as_ref().unwrap().voted());
    s.wait("teammate saw vote", |_| barrier.join("vote").is_file());
    s.click("surrender");
    s.wait("withdrawn", |c| votes(c) == 0);
    s.key(Key::Escape, false);
    s.page(Page::Battle);
    s.wait("alone with an observer", |c| {
        c.view.as_ref().unwrap().crew.as_ref().unwrap().commanders.len() == 1
    });
    let view = s.app.view.as_ref().unwrap();
    assert!(!view.eliminated && view.finished.is_none());
    s.wait("route restored", |c| !c.link.is_waiting());
    s.key(Key::G, false);
    s.wait("still controlling", |c| !toggle(c));
    leave(s);
}

fn guest(s: &mut Session, role: &str) {
    let barrier = PathBuf::from(env::var_os("W22_PARTY_FLAGS").unwrap());
    let watch = role == "Смотритель";
    let same = role != "Вега";
    s.click(("row", 1usize));
    s.page(Page::Connect);
    type_into(s, "guest", role);
    if same && !watch {
        // Never capture the live invitation or a private network address.
        type_into(s, "peer", "127.0.0.1:22022 C-00000000000000000000000000000000");
        assert_eq!(s.app.connect.invitation, format!("C-{}", "0".repeat(32)));
        s.wait("preview", |c| {
            c.reel.as_ref().is_some_and(|r| r.name == "orbit" && r.ready())
        });
        s.frame(vec![Event::PointerMoved(s.area.min)]);
        s.capture("join-team");
    }
    type_into(s, "peer", &env::var("W22_PARTY_JOIN").unwrap());
    assert_eq!(s.app.connect.ip, "127.0.0.1");
    assert_eq!(!s.app.connect.invitation.is_empty(), same);
    s.click("connect");
    ready(s);
    let room = s.app.room.as_ref().unwrap();
    assert_eq!(room.local, usize::from(!same));
    assert_eq!(room.observer(), watch);
    assert_eq!(room.invitations.is_none(), watch);
    assert_eq!(room.members[room.seat].name, role);
    if watch {
        assert!(s.ctx.read_response(egui::Id::unique("ready")).is_none());
    } else {
        if same {
            assert!(room.address.is_none());
            s.frame(vec![Event::PointerMoved(s.area.min)]);
            s.capture("team-room");
        }
        s.click("ready");
    }
    field(s);
    assert_eq!(s.app.read_only(), watch);
    if same && !watch {
        return ally(s, &barrier);
    }
    if watch {
        s.wait("spectator sees off", |c| !toggle(c));
        fs::write(barrier.join("off"), []).unwrap();
        s.wait("spectator sees on", toggle);
        s.key(Key::Escape, false);
        s.page(Page::Pause);
        assert!(s.ctx.read_response(egui::Id::unique("surrender")).is_none());
        s.key(Key::Escape, false);
    }
    s.wait("last commander left", |c| c.page == Page::Results);
    let end = s.app.view.as_ref().unwrap().finished.as_ref().unwrap();
    assert!(!end.incomplete && end.winner == Some(1));
    eprintln!(
        "{role} confirmed winner after voluntary departure at {}",
        end.tick
    );
}

pub(super) fn exercise(s: &mut Session) {
    assert!(s.app.online, "requires a release-approved core");
    if let Ok(role) = env::var("W22_PARTY_GUEST") {
        return guest(s, &role);
    }
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let flags = tempfile::tempdir().unwrap();
    s.click(("row", 0usize));
    s.page(Page::Create);
    s.click(("match-type", 0usize));
    s.click(("capacity", 0usize));
    type_into(s, "port-local", &port.to_string());
    s.click("connect");
    s.wait("room created", |c| {
        c.room.as_ref().is_some_and(|r| r.invitations.is_some())
    });
    let keys = s.app.room.as_ref().unwrap().invitations.clone().unwrap();
    let mut guests = Vec::new();
    for (name, code) in [
        ("Альтаир", keys.command),
        ("Смотритель", keys.watch),
        ("Вега", String::new()),
    ] {
        let join = format!("127.0.0.1:{port} {code}");
        guests.push(
            Command::new(env::current_exe().unwrap())
                .env_remove("W22_CONTROL_SESSION")
                .env("W22_RELEASE_CORE", bridge::core_path().unwrap())
                .env("W22_PARTY_GUEST", name)
                .env("W22_PARTY_FLAGS", flags.path())
                .env("W22_PARTY_JOIN", join.trim())
                .args([
                    "--ignored",
                    "--exact",
                    "ui::journey::player_controls",
                    "--nocapture",
                ])
                .spawn()
                .unwrap(),
        );
    }
    ready(s);
    s.click("ready");
    s.wait("three ready", |c| c.room.as_ref().is_some_and(|r| r.can_start));
    s.click("start");
    field(s);
    assert!(toggle(&s.app));
    s.click(("act", 6usize));
    s.wait("my switch off", |c| !toggle(c));
    s.wait("shared switch on", toggle);
    s.wait("vote from teammate", |c| votes(c) == 1);
    assert!(!s.app.view.as_ref().unwrap().crew.as_ref().unwrap().voted());
    fs::write(flags.path().join("vote"), []).unwrap();
    s.wait("teammate withdrew", |c| votes(c) == 0);
    leave(s);
    for mut proc in guests {
        assert!(proc.wait().unwrap().success());
    }
}
