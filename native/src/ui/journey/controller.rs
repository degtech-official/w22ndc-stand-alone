//! Optional acceptance scenario. Use the supplied stdio adapter and an
//! isolated player profile. The controller reads the same side projection
//! as the UI. The only path from controller to game is tools/call.
use super::*;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
};
use w22_companion::session::Role;
use w22_orders::pilot::Pilot;
use w22_protocol::state::ResultView;

struct Adapter {
    child: Child,
    responses: Receiver<String>,
    number: u64,
}

impl Drop for Adapter {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}

impl Adapter {
    fn start(path: &Path) -> Self {
        let mut child = Command::new(path)
            .arg("--stdio")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let reader = BufReader::new(child.stdout.take().unwrap());
        let (send, responses) = mpsc::channel();
        thread::spawn(move || {
            for message in reader.lines() {
                if send.send(message.unwrap()).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            responses,
            number: 0,
        }
    }
    fn request(&mut self, s: &mut Session, method: &str, params: Value) -> Value {
        self.number += 1;
        let message = json!({"jsonrpc":"2.0","id":self.number,"method":method,"params":params});
        let input = self.child.stdin.as_mut().unwrap();
        writeln!(input, "{message}").unwrap();
        input.flush().unwrap();
        let start = Instant::now();
        loop {
            assert!(
                start.elapsed() < Duration::from_secs(12),
                "adapter timed out: {method}"
            );
            match self.responses.recv_timeout(Duration::from_millis(6)) {
                Ok(line) => {
                    let response: Value = serde_json::from_str(&line).unwrap();
                    assert_eq!(response["id"], self.number);
                    assert!(response["error"].is_null(), "{}", response["error"]);
                    return response["result"].clone();
                }
                Err(RecvTimeoutError::Disconnected) => panic!("adapter exited"),
                Err(RecvTimeoutError::Timeout) => s.idle(),
            }
        }
    }
    fn tool(&mut self, s: &mut Session, name: &str, args: Value) -> Value {
        let mut reply = self.request(s, "tools/call", json!({"name":name,"arguments":args}));
        reply["structuredContent"].take()
    }

    fn authorize(&mut self, s: &mut Session) {
        let handshake = self.request(s, "initialize", json!({}));
        assert_eq!(handshake["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
        s.click("ai-hud");
        s.page(Page::Assistant);
        s.click(("granted", 0usize));
        s.click("allow-module");
        assert_eq!(s.app.ai.state.role, Role::Advisor);
        let mut card = self.tool(s, "read_client", json!({}));
        assert_eq!(card["data"]["edit"], true, "{card}");
        let mut draft = card["data"]["example"].take();
        draft["add"][0]["label"] = json!("Эскорт");
        let preview = self.tool(s, "validate_client", draft.clone());
        assert_eq!(preview["ok"], true, "{preview}");
        let reply = self.tool(s, "change_client", draft);
        assert_eq!(reply["data"]["issued"], false, "{reply}");
        let scene = self.tool(s, "observe_side", json!({}));
        let side = &scene["data"]["side"];
        let collector = &side["units"][0];
        assert_eq!(collector["autoCollect"], true);
        let disable = json!({"units":[collector["id"]],"enabled":false,"tick":side["tick"]});
        let denied = self.tool(s, "set_auto_collect", disable);
        assert_eq!(denied["code"], "ROLE");
        let order = json!({"type":"stop","units":[collector["id"]]});
        let probe = json!({"orders":[order],"tick":side["tick"]});
        let refused = self.tool(s, "send_orders", probe.clone());
        assert_eq!(refused["code"], "ROLE");
        s.click(("granted", 1usize));
        assert_eq!(s.app.ai.state.role, Role::Pilot);
        s.click("take-control");
        let revoked = self.tool(s, "send_orders", probe);
        assert_eq!(revoked["code"], "ROLE");
        s.click(("granted", 1usize));
        s.idle();
        let reopened = self.tool(s, "observe_side", json!({}));
        assert_eq!(reopened["data"]["role"], "pilot");
        s.capture("55-control");
        s.key(Key::Escape, false);
        s.page(Page::Battle);
        assert_eq!(s.app.ai.state.layout.buttons.len(), 1);
        let scene = self.tool(s, "observe_side", json!({}));
        let tick = &scene["data"]["side"]["tick"];
        let reply = self.tool(
            s,
            "set_auto_collect",
            json!({"units":[collector["id"]],"enabled":false,"tick":tick}),
        );
        assert_eq!(
            reply["data"],
            json!({"count":1,"enabled":false,"pending":false}),
            "{reply}"
        );
        let units = self.tool(s, "observe_units", json!({"limit":1}));
        assert_eq!(units["data"]["result"]["rows"][0]["autoCollect"], false);
        let u = &s.app.view.as_ref().unwrap().units[0];
        assert!(!s.app.battle.as_ref().unwrap().harvest.enabled(u));
    }
}

fn fast(s: &mut Session) {
    s.key(Key::Escape, false);
    s.page(Page::Pause);
    s.wait("paused", |c| c.paused);
    s.click(("session-speed", 3usize));
    s.wait("speed", |c| c.rate == 8);
    s.click("resume");
    s.page(Page::Battle);
}

fn play(s: &mut Session, mut adapter: Option<&mut Adapter>) -> ResultView {
    let mut pilot = Pilot::default();
    let mut next = 0;
    let mut checkpoint = 0;
    let mut sent = 0;
    let mut declined = 0;
    let mut exported = false;
    let mut peak = 0;
    let mut took_fire = false;
    let start = Instant::now();
    loop {
        s.idle();
        let v = s.app.view.as_deref().unwrap();
        let t = v.tick;
        if let Some(result) = &v.finished {
            assert!(!result.incomplete && result.winner.is_some());
            eprintln!(
                "MCP run {} commands {sent} refused {declined} peak {peak} {result:?}",
                adapter.is_some()
            );
            assert!(result.stats[0].built > 0 && result.stats[0].gathered > 0 && result.stats[0].damage > 0);
            if adapter.is_some() {
                assert!(sent > 50 && exported);
            }
            return result.clone();
        }
        assert!(
            t < 60 * 3600 && start.elapsed().as_secs() < 1200,
            "timeout at {t}"
        );
        if t >= checkpoint {
            eprintln!(
                "replay={} tick={t} units={} built={} damage={} submitted={sent} stale={declined}",
                s.app.is_replay(),
                v.units.len(),
                v.stats.built,
                v.stats.damage
            );
            checkpoint = t + 60 * 180;
        }
        peak = peak.max(v.units.len());
        let inspect = !exported && v.stats.built >= 3 && adapter.is_some();
        let attack = !took_fire
            && adapter.is_some()
            && s.ctx.read_response(egui::Id::unique("attack-warning")).is_some();
        if let Some(bridge) = adapter.as_mut()
            && t >= next
        {
            next = t + 60;
            let orders = pilot.think(v);
            if !orders.is_empty() {
                let reply = bridge.tool(s, "send_orders", json!({"tick":t,"orders":orders}));
                if reply["ok"] == true {
                    assert_eq!(reply["data"]["submitted"].as_array().unwrap().len(), orders.len());
                    sent += orders.len()
                } else if s.app.page != Page::Results {
                    let reason = reply["code"].as_str().unwrap();
                    assert!(
                        matches!(reason, "TARGET" | "STALE" | "OWNERSHIP"),
                        "{reply} for {orders:?}"
                    );
                    declined += 1;
                }
            }
        }
        if inspect && s.app.page == Page::Battle {
            s.key(Key::Num1, false);
            s.capture("56-autopilot");
            exported = true;
        }
        if attack && s.app.page == Page::Battle {
            took_fire = true;
            s.key(Key::F1, false);
            s.capture("57-engagement");
        }
        thread::sleep(Duration::from_millis(if adapter.is_some() { 24 } else { 105 }));
    }
}

pub(super) fn exercise(s: &mut Session, bin: &Path) {
    s.area = Rect::from_min_size(Pos2::ZERO, vec2(1440., 810.));
    s.click(("row", 0usize));
    s.page(Page::Create);
    s.click(("match-type", 1usize));
    s.click(("capacity", 0usize));
    s.click(("text", "seed"));
    s.key(Key::A, true);
    s.frame(vec![Event::Text("0".into())]);
    assert_eq!(s.app.connect.seed, "0");
    s.click("connect");
    s.page(Page::Lobby);
    s.click("start");
    s.page(Page::Battle);
    s.wait("terrain", |c| c.scene.as_ref().is_some_and(|r| !r.busy()));
    let mut adapter = Adapter::start(bin);
    adapter.authorize(s);
    fast(s);
    let result = play(s, Some(&mut adapter));
    drop(adapter);
    s.page(Page::Results);
    assert_eq!(s.app.ai.state.role, Role::Off);
    s.click("result-sides");
    s.wait("standings", |c| c.sessions.show_report && c.reel.is_none());
    s.capture("58-mcp-result");
    s.click("main-after");
    s.page(Page::Home);
    s.click(("row", 5usize));
    s.wait("saved game", |c| {
        c.page == Page::Replays && c.library.iter().any(|r| r.complete)
    });
    let entry = s
        .app
        .library
        .iter()
        .find(|r| r.complete && r.ticks == result.tick && r.seed == "0")
        .unwrap()
        .key
        .clone();
    s.click(("entry", entry.as_str()));
    s.click("start-review");
    s.page(Page::Battle);
    assert!(s.app.is_replay());
    assert_eq!(s.app.ai.state.role, Role::Off);
    assert!(s.app.ai.state.layout.buttons.is_empty());
    fast(s);
    assert_eq!(play(s, None), result);
    s.click("result-sides");
    s.wait("replay", |c| c.sessions.show_report && c.reel.is_none());
    s.capture("59-mcp-replay");
}

/// Same machine and pair of magazines as the mouse scenario, in the same
/// training match. Use the actual stdio adapter and the player's consent UI.
pub(super) fn battery(s: &mut Session, bin: &Path, id: Id, goal: Pos) {
    use w22_protocol::catalog::{Part::*, defaults};
    let mut mcp = Adapter::start(bin);
    let handshake = mcp.request(s, "initialize", json!({}));
    assert_eq!(handshake["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
    s.click("ai-hud");
    s.page(Page::Assistant);
    s.click(("granted", 0usize));
    assert_eq!(s.app.ai.state.role, Role::Advisor);
    let catalog = mcp.tool(s, "list_parts", json!({}));
    let parts = catalog["data"]["parts"].as_array().unwrap();
    let client = mcp.tool(s, "read_client", json!({}));
    assert_eq!(
        client["data"]["saving"],
        json!({"writing":false,"vote":null,"lastTick":null})
    );
    assert_eq!(parts.len(), w22_protocol::catalog::PARTS.len());
    assert!(
        parts
            .iter()
            .all(|p| p["purpose"].as_str().is_some_and(|t| t.chars().count() > 16))
    );
    let keys = parts
        .iter()
        .map(|p| p["kind"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        keys.iter()
            .copied()
            .filter(|k| k.starts_with("track-"))
            .collect::<Vec<_>>(),
        ["track-light", "track-medium", "track-large"]
    );
    assert!(
        !keys
            .iter()
            .any(|k| k.starts_with("left-") || k.starts_with("right-"))
    );
    let part = |kind: Part| parts.iter().find(|p| p["kind"] == json!(kind)).unwrap();
    for (h, n) in [(HullXs, 1), (HullS, 2), (HullM, 3), (HullL, 5)] {
        assert_eq!(part(h)["frame"]["guns"], n);
    }
    for kind in [GunLight, GunMedium, GunPrecision, GunHeavy, AntiAir, Art] {
        assert_eq!(part(kind)["targets"]["air"], matches!(kind, GunLight | AntiAir));
    }
    let mut kit = defaults()[3].parts.clone();
    kit.remove(5);
    kit.extend([TrackMedium, AntiAir]);
    let plan = mcp.tool(s, "plan_assembly", json!({"parts":kit}));
    let result = &plan["data"]["result"];
    assert_eq!(
        result["issues"],
        json!([
            {"reason":"excess","kind":"track-medium","count":1},
            {"reason":"missing","kind":"motor-heavy","count":1},
            {"reason":"magazine","gun":"anti-air","number":2}
        ]),
        "{plan}"
    );
    assert!(result["order"].is_null());

    let units = mcp.tool(s, "observe_units", json!({}));
    let u = units["data"]["result"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["body"]["id"] == id)
        .unwrap();
    assert_eq!(u["stations"][0]["number"], 1);
    assert_eq!(u["stations"][0]["rounds"], 42);
    assert_eq!(u["stations"][1]["exposed"], true);
    assert_eq!(u["stations"][1]["rounds"], 5);
    assert_eq!(u["totalRounds"], 47);
    let policy = json!({"type":"autoScrap","on":true,"threshold":64,"exclude":["hull-l","cpu"]});
    let now = units["data"]["tick"].clone();
    let refused = mcp.tool(s, "send_orders", json!({"tick":now,"orders":[policy]}));
    assert_eq!(refused["code"], "ROLE");
    s.click(("granted", 1usize));
    s.key(Key::Escape, false);
    s.page(Page::Battle);
    let scene = mcp.tool(s, "observe_side", json!({}));
    let side = &scene["data"]["side"];
    let right = side["units"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["id"] == id)
        .unwrap();
    assert_eq!(right["stations"][1]["mag"], u["stations"][1]["mag"]);
    let send = mcp.tool(
        s,
        "send_orders",
        json!({"tick":side["tick"],"orders":[policy,
            {"type":"salvo","units":[id],"station":2,"x":goal.x,"y":goal.y}
        ]}),
    );
    assert_eq!(send["ok"], true, "{send}");
    s.wait("second barrel via stdio", |client| {
        let v = client.view.as_ref().unwrap();
        assert!(
            v.tick - side["tick"].as_i64().unwrap() < 1800,
            "the side did not receive both MCP orders"
        );
        v.unit(id).is_some_and(|u| u.secondary[0].shot == 2) && v.auto_scrap.on
    });
    let store = mcp.tool(s, "observe_workshop", json!({}));
    let rule = &store["data"]["result"]["autoScrap"];
    assert_eq!(rule["threshold"], 64);
    assert_eq!(rule["exclude"], json!(["hull-l", "cpu"]));
    let g = s.app.view.as_ref().unwrap().unit(id).unwrap();
    assert_eq!(g.rounds(), 42);
    assert_eq!(g.secondary[0].rounds(g), 4);
}
