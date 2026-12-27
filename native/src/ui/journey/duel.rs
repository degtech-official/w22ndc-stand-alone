//! Two Windows or Mac clients, each with a fresh profile and a separate
//! approved core. No core injection, no roster edits and no clock shortcuts.
use super::*;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener};

pub(super) fn type_into(s: &mut Session, key: &str, value: &str) {
    s.click(("text", key));
    s.key(Key::A, true);
    s.frame(vec![Event::Text(value.to_owned())]);
    s.idle();
}

fn fill_address(s: &mut Session, port: u16) {
    let name = s.app.connect.guest.clone();
    assert!(name.starts_with("Север-") && clean_guest(&name));
    type_into(
        s,
        "peer",
        &SocketAddrV4::new(Ipv4Addr::LOCALHOST, port).to_string(),
    );
    assert_eq!(s.app.connect.ip, "127.0.0.1");
    assert_eq!(s.app.connect.port, port.to_string());
    s.click("room-updates");
    s.page(Page::Updates);
    let ctx = s.ctx.clone();
    s.wait("local cache", |c| {
        c.updates.settled()
            && ctx
                .read_response(egui::Id::unique("query"))
                .is_some_and(|r| r.sense.senses_click())
    });
    let accepted = user::data().unwrap().join("Updates").join("accepted.json");
    assert!(!accepted.exists());
    s.key(Key::Escape, false);
    s.page(Page::Connect);
    assert_eq!(s.app.connect.ip, "127.0.0.1");
    assert_eq!(s.app.connect.port, port.to_string());
    assert_eq!(s.app.connect.guest, name);
    s.wait("orbit frame", |c| {
        c.reel.as_ref().is_some_and(|r| r.name == "orbit" && r.ready())
    });
    s.capture("61-connect");
}

fn clean_guest(name: &str) -> bool {
    name != "Север" && w22_protocol::orders::clean(name, 24)
}

fn guest(s: &mut Session, port: u16) {
    s.click(("row", 1usize));
    s.page(Page::Connect);
    fill_address(s, port);
    let name = s.app.connect.guest.clone();
    type_into(s, "guest", "Север");
    assert_eq!(s.app.connect.guest, "Север");
    s.click("connect");
    s.wait("duplicate name", |c| c.connect.issue.is_some() && !c.connect.busy);
    assert!(s.app.connect.issue.unwrap().contains("имя"));
    s.page(Page::Connect);
    s.capture("62-duplicate");
    type_into(s, "guest", &name);
    assert_eq!(s.app.connect.port, port.to_string());
    assert_eq!(s.app.connect.guest, name);
    s.click("connect");
    s.wait("entrance", |c| c.room.as_ref().is_some_and(|r| r.checked));
    let room = s.app.room.as_ref().unwrap();
    assert_eq!(room.mode, Mode::Join);
    assert_eq!(room.local, 1);
    assert_eq!(room.members[1].name, name);
    assert_eq!(room.members[0].name, "Север");
    assert_eq!(Profile::load().name, "Север");
    assert_eq!(room.seed, "482731");
    s.capture("63-room");
    s.click("ready");
    harvest(s, 1);
    s.wait("guest result", |c| c.page == Page::Results);
    let v = s.app.view.as_deref().unwrap();
    let result = v.finished.as_ref().unwrap();
    assert_eq!(result.winner, Some(1));
    assert!(!result.incomplete);
    assert_eq!(result.stats.len(), 2);
    for a in &result.stats {
        assert!(a.gathered > 0 && a.cycles >= 1)
    }
    eprintln!(
        "Winner {:?} at {} both sides delivered {:?}",
        result.winner, result.tick, result.stats
    );
    assert!(
        !user::data()
            .unwrap()
            .join("Updates")
            .join("accepted.json")
            .exists()
    );
    s.capture("65-guest-result");
}

fn harvest(s: &mut Session, side: usize) {
    s.wait("online field", |c| {
        c.page == Page::Battle && c.scene.as_ref().is_some_and(|r| !r.busy())
    });
    let v = s.app.view.as_ref().unwrap();
    assert_eq!(v.side, side);
    assert!(v.units.iter().all(|u| u.body.side == side));
    let b = v
        .units
        .iter()
        .find(|u| u.component(Part::Manipulator))
        .unwrap()
        .body;
    let pile = v.piles.iter().find(|p| p.label == "Связь и шасси").unwrap().at;
    let at = s.app.battle.as_ref().unwrap().cam.project(b.at, b.height / 2);
    s.at(at, PointerButton::Primary);
    s.key(Key::Space, false);
    let mini = s
        .ctx
        .read_response(egui::Id::unique("mini"))
        .unwrap()
        .interact_rect;
    let mark = crate::scene::camera::mini(mini, pile);
    s.frame(vec![Event::PointerMoved(mark)]);
    s.frame(vec![Event::Zoom(4.)]);
    s.at(mark, PointerButton::Secondary);
    s.frame(vec![Event::PointerMoved(s.area.center())]);
    assert_eq!(s.app.battle.as_ref().unwrap().target.unwrap().2, Op::Collect);
    s.wait("collect online", |c| {
        c.view
            .as_ref()
            .is_some_and(|v| v.unit(b.id).is_some_and(|u| u.train().next().is_some()))
    });
    s.wait("delivery", |c| {
        c.view
            .as_ref()
            .is_some_and(|v| v.stats.cycles > 0 && v.unit(b.id).is_some_and(|u| u.train().next().is_none()))
    });
    s.capture(if side == 0 { "64-host" } else { "64-guest" });
}

pub(super) fn exercise(s: &mut Session) {
    assert!(s.app.online, "requires a release-approved core");
    if let Ok(value) = env::var("W22_CONTROL_GUEST") {
        return guest(s, value.parse().unwrap());
    }
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    s.click(("row", 0usize));
    s.page(Page::Create);
    s.click(("match-type", 0usize));
    s.click(("capacity", 0usize));
    type_into(s, "port-local", &port.to_string());
    assert_eq!(s.app.connect.port, port.to_string());
    s.click("connect");
    s.wait("room created", |c| c.page == Page::Lobby);
    assert_eq!(s.app.room.as_ref().unwrap().mode, Mode::Host);
    // The guest gets a new tempdir, its own renderer and a fresh profile.
    let mut guest = Command::new(env::current_exe().unwrap())
        .env_remove("W22_CONTROL_SESSION")
        .env("W22_RELEASE_CORE", bridge::core_path().unwrap())
        .env("W22_CONTROL_GUEST", port.to_string())
        .args([
            "--ignored",
            "--exact",
            "ui::journey::player_controls",
            "--nocapture",
        ])
        .spawn()
        .unwrap();
    s.wait("guest joined", |c| {
        c.room.as_ref().is_some_and(|r| r.members.len() == 2 && r.checked)
    });
    s.click("ready");
    s.wait("both ready", |c| c.room.as_ref().is_some_and(|r| r.can_start));
    s.click("start");
    harvest(s, 0);
    s.wait("both convoys back", |c| {
        c.view.as_ref().is_some_and(|v| v.tick >= 3000)
    });
    s.key(Key::Escape, false);
    s.page(Page::Pause);
    assert!(!s.app.paused);
    s.click("pause-home");
    s.click("confirm-leave");
    s.wait("exit", |c| c.page == Page::Home);
    let began = Instant::now();
    loop {
        if let Some(result) = guest.try_wait().unwrap() {
            assert!(result.success(), "guest failed: {result}");
            break;
        }
        assert!(
            began.elapsed() < Duration::from_secs(110),
            "waiting for guest result"
        );
        thread::sleep(Duration::from_millis(100))
    }
}
