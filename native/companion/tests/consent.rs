use serde_json::{Value, json};
use w22_companion::{
    controls::{Gesture, Layout},
    formation::known,
    link::Call,
    session::{Context, Effect, Role, Session},
};
use w22_core::world::World;
use w22_protocol::{
    math::{EDGE, pt},
    orders::{Op, Order},
    state::View,
    terrain::Map,
};
fn call(name: &str, args: Value) -> Call {
    Call {
        name: name.into(),
        args,
    }
}
fn ctx<'a>(v: &'a View, map: &'a Map) -> Context<'a> {
    Context {
        view: Some(v),
        map: Some(map),
        paused: false,
        projects: &[],
        keys: &[],
        selected: &[],
        groups: None,
        harvest: None,
    }
}
fn data(s: &mut Session, c: &Context<'_>, name: &str, args: Value) -> Value {
    let Effect::Data(v) = s.call(&call(name, args), c).unwrap() else {
        panic!("unexpected effect")
    };
    v
}
fn denied(s: &mut Session, c: &Context<'_>, name: &str, args: Value) -> &'static str {
    s.call(&call(name, args), c).err().unwrap()
}
#[test]
fn crew_observation_never_grants_a_spectator_control() {
    use w22_protocol::state::{Commander, Crew, Directive};
    let w = World::new(482731, 2).unwrap();
    let mut v = w.view(0);
    let id = v.units[1].body.id;
    v.crew = Some(Crew {
        observer: true,
        seat: 2,
        commanders: vec![
            Commander {
                seat: 0,
                name: "Север".into(),
                agrees: true,
                reconnect_seconds: None,
            },
            Commander {
                seat: 1,
                name: "Альтаир".into(),
                agrees: false,
                reconnect_seconds: Some(42),
            },
        ],
        orders: vec![Directive {
            seat: 0,
            name: "Север".into(),
            unit: id,
            op: Op::Scan,
            tick: 0,
        }],
        vote_seconds: 28,
    });
    let c = ctx(&v, &w.field.map);
    let mut s = Session::default();
    s.role = Role::Pilot;
    let summary = data(&mut s, &c, "observe_side", json!({}));
    assert_eq!(summary["side"]["deployment"], json!(v.deployment));
    let observation = &summary["side"]["crew"];
    assert_eq!(observation["observer"], true);
    assert_eq!(observation["commanders"][1]["reconnectSeconds"], 42);
    assert_eq!(observation["orders"][0]["unit"], id);
    assert_eq!(observation["orders"][0]["name"], "Север");
    assert_eq!(observation["voteSeconds"], 28);
    assert_eq!(observation, &data(&mut s, &c, "order_status", json!({}))["crew"]);
    assert!(!summary.to_string().contains("invitation"));
    assert_eq!(
        denied(
            &mut s,
            &c,
            "set_auto_collect",
            json!({"units":[v.units[0].body.id],"enabled":false,"tick":v.tick})
        ),
        "OBSERVER"
    );
    let scan = Order::new(Op::Scan).one(id);
    assert_eq!(
        denied(&mut s, &c, "send_orders", json!({"orders":[scan],"tick":0})),
        "OBSERVER"
    );
    assert_eq!(
        denied(
            &mut s,
            &c,
            "suggest",
            json!({"message":"Разведка","orders":[scan],"points":[]})
        ),
        "OBSERVER"
    );
}

#[test]
fn shared_collection_is_visible_and_only_full_control_can_switch_owned_collectors() {
    use w22_orders::harvest::Harvest;
    let w = World::new(482731, 2).unwrap();
    let v = w.view(0);
    let id = v.units[0].body.id;
    let other = v.units[1].body.id;
    let map = &w.field.map;
    let mut h = Harvest::default();
    let mut s = Session::default();
    let c = Context {
        harvest: Some(&h),
        ..ctx(&v, map)
    };
    let tool = "set_auto_collect";
    let args = json!({"units":[id],"enabled":false,"tick":v.tick});
    assert_eq!(denied(&mut s, &c, tool, args.clone()), "ROLE");
    s.role = Role::Advisor;
    let screen = data(&mut s, &c, "observe_side", json!({}));
    assert_eq!(screen["side"]["units"][0]["autoCollect"], true);
    assert!(screen["side"]["units"][1]["autoCollect"].is_null());
    assert_eq!(denied(&mut s, &c, tool, args.clone()), "ROLE");
    s.role = Role::Pilot;
    assert_eq!(
        denied(
            &mut s,
            &Context {
                paused: true,
                ..ctx(&v, map)
            },
            tool,
            args.clone()
        ),
        "READ_ONLY"
    );
    assert_eq!(
        denied(
            &mut s,
            &c,
            tool,
            json!({"units":[id],"enabled":true,"tick":v.tick+1})
        ),
        "STALE"
    );
    for invalid in [
        json!({"units":[],"enabled":true,"tick":0}),
        json!({"units":[id],"enabled":"on","tick":0}),
        json!({"units":[id],"enabled":false,"tick":0,"side":0}),
    ] {
        assert_eq!(denied(&mut s, &c, tool, invalid), "SCHEMA");
    }
    for (bad, reason) in [
        (id, "INTENT"),
        (other, "INTENT"),
        (w.view(1).units[0].body.id, "OWNERSHIP"),
    ] {
        assert_eq!(
            denied(
                &mut s,
                &c,
                tool,
                json!({"units":[id,bad],"enabled":false,"tick":v.tick})
            ),
            reason
        );
    }
    s.manual.insert(id);
    assert_eq!(denied(&mut s, &c, tool, args.clone()), "MANUAL");
    s.manual.clear();
    let Effect::Collection(ids, on) = s.call(&call(tool, args.clone()), &c).unwrap() else {
        panic!()
    };
    assert_eq!(ids, vec![id]);
    assert!(!on);
    assert_eq!(denied(&mut s, &c, tool, args), "RATE");
    h.toggle(&ids, on);
    let c = Context {
        harvest: Some(&h),
        ..ctx(&v, map)
    };
    let summary = data(&mut s, &c, "observe_side", json!({}));
    assert_eq!(summary["side"]["units"][0]["autoCollect"], false);
    let page = data(&mut s, &c, "observe_units", json!({"limit":1}));
    assert_eq!(page["result"]["rows"][0]["autoCollect"], false);
    let scout = data(&mut s, &c, "observe_units", json!({"offset":1,"limit":1}));
    assert!(scout["result"]["rows"][0]["autoCollect"].is_null());
}
#[test]
fn permissions_manual_override_receipts_and_no_quitting() {
    let w = World::new(482731, 2).unwrap();
    let v = w.view(0);
    let c = ctx(&v, &w.field.map);
    let mut s = Session::default();
    let unit = v.units[0].body.id;
    let order = Order::new(Op::Move).one(unit).at(pt(-207000, 186000));
    let input = json!({"orders":[order],"tick":0});
    assert_eq!(denied(&mut s, &c, "observe_side", json!({})), "ROLE");
    s.role = Role::Advisor;
    assert_eq!(denied(&mut s, &c, "send_orders", input.clone()), "ROLE");
    assert_eq!(
        denied(&mut s, &c, "change_client", json!({"base":0,"theme":"mint"})),
        "NO_EDIT"
    );
    let suggestion = call(
        "suggest",
        json!({"message":"Разведка","orders":[order],"points":[{"x":0,"y":0}]}),
    );
    assert!(matches!(s.call(&suggestion, &c), Ok(Effect::Proposed)));
    assert!(v.units[0].queue.is_empty());
    assert_eq!(s.accept(&v).unwrap(), vec![order.clone()]);
    assert!(s.accept(&v).is_err());
    s.role = Role::Pilot;
    s.override_orders(&order);
    assert_eq!(denied(&mut s, &c, "send_orders", input.clone()), "MANUAL");
    s.manual.clear();
    assert_eq!(
        denied(
            &mut s,
            &c,
            "send_orders",
            json!({"tick":0,"orders":[{"type":"resign"}]})
        ),
        "SCHEMA"
    );
    assert!(matches!(s.call(&call("send_orders",input.clone()),&c),Ok(Effect::Submit(x)) if x==vec![order]));
    assert_eq!(denied(&mut s, &c, "send_orders", input), "RATE");
    s.remember(27);
    s.receipt(27, "OK");
    assert_eq!(
        data(&mut s, &c, "order_status", json!({}))["receipts"][0],
        json!([27, "OK"])
    );
}
#[test]
fn changes_are_transactional_do_not_authorize_orders_and_never_grant_permissions() {
    let w = World::new(482731, 4).unwrap();
    let v = w.view(0);
    let selected = v.units.iter().map(|u| u.body.id).collect::<Vec<_>>();
    let keys = vec!["K".to_string()];
    let c = Context {
        selected: &selected,
        keys: &keys,
        ..ctx(&v, &w.field.map)
    };
    let mut s = Session::default();
    s.role = Role::Advisor;
    s.edit = true;
    let initial = w.digest();
    let mut example = data(&mut s, &c, "read_client", json!({}))["example"].clone();
    example["add"][0]["key"] = json!("K");
    let test = data(&mut s, &c, "validate_client", example.clone());
    assert_eq!(test["issued"], false);
    assert_eq!(
        test["preview"][0]["orders"].as_array().unwrap().len(),
        selected.len()
    );
    assert!(s.layout.buttons.is_empty());
    assert!(matches!(
        s.call(&call("change_client", example.clone()), &c),
        Ok(Effect::Revised)
    ));
    assert_eq!(s.layout.buttons.len(), 1);
    assert_eq!(s.layout.revision, 1);
    assert_eq!(denied(&mut s, &c, "change_client", example.clone()), "STALE");
    for (field, val, code) in [
        ("key", json!("Escape"), "KEY_BUSY"),
        ("icon", json!([[[2, 1], [0, 35]]]), "SCHEMA"),
        ("steps", json!([{"action":"pursue","wait":true}]), "OPTIONS"),
        ("steps", json!([{"action":"move"},{"action":"attack"}]), "GESTURE"),
    ] {
        let mut bad = example.clone();
        bad["base"] = json!(1);
        bad["add"][0][field] = val;
        assert_eq!(denied(&mut s, &c, "change_client", bad), code);
        assert_eq!(s.layout.revision, 1)
    }
    for bad in [
        json!({"base":1,"damage":1000}),
        json!({"base":1,"server":{"stock":[]}}),
        json!({"base":1,"add":[{"steps":[{"action":"revealHiddenUnit"}]}]}),
        json!({"base":1,"permissions":"pilot"}),
    ] {
        assert_eq!(denied(&mut s, &c, "change_client", bad), "CORE_PROTECTED");
        assert!(s.protected_warning)
    }
    assert_eq!(s.role, Role::Advisor);
    assert_eq!(s.layout.revision, 1);
    assert_eq!(w.digest(), initial);
    s.undo(1, &keys).unwrap();
    assert_eq!(s.layout.revision, 2);
    assert!(s.layout.buttons.is_empty());
    assert_eq!(
        denied(
            &mut s,
            &c,
            "send_orders",
            json!({"orders":[{"type":"stop","units":selected}],"tick":0})
        ),
        "ROLE"
    );
}
#[test]
fn hidden_positions_and_unknown_ids_have_identical_answers() {
    let mut w = World::new(482731, 2).unwrap();
    let first = w.view(0);
    let foe = w.units[2].body.id;
    let a = w.units[2].body.at;
    w.units[2].body.at = pt(300000, -280000);
    w.observe();
    let second = w.view(0);
    let c1 = ctx(&first, &w.field.map);
    let c2 = ctx(&second, &w.field.map);
    let mut s = Session::default();
    s.role = Role::Pilot;
    for name in [
        "observe_side",
        "observe_units",
        "observe_contacts",
        "observe_piles",
        "observe_workshop",
        "order_status",
    ] {
        assert_eq!(
            data(&mut s, &c1, name, json!({})),
            data(&mut s, &c2, name, json!({}))
        );
    }
    assert_eq!(known(&first, a), 0);
    let result = data(&mut s, &c1, "observe_map", json!({"center":a,"radius":2}));
    assert!(result["result"]["rows"][2][2].is_null());
    let me = first.units[0].body.id;
    for target in [foe, 5555555] {
        let input = json!({"orders":[Order::new(Op::Attack).one(me).target(target)],"tick":0});
        assert_eq!(denied(&mut s, &c1, "send_orders", input.clone()), "TARGET");
        assert_eq!(denied(&mut s, &c2, "send_orders", input), "TARGET");
    }
}
#[test]
fn local_algorithm_obeys_radio_known_geometry_and_cancellation() {
    let w = World::new(482731, 2).unwrap();
    let mut v = w.view(0);
    let mut s = Session::default();
    s.role = Role::Advisor;
    let raw = data(&mut s, &ctx(&v, &w.field.map), "read_client", json!({}))["example"].clone();
    let layout = Layout::default()
        .draft(serde_json::from_value(raw).unwrap(), &[])
        .unwrap();
    let b = &layout.buttons[0];
    let ids = v.units.iter().map(|u| u.body.id).collect::<Vec<_>>();
    let g = Gesture {
        at: v.home.at.offset(0, -92000),
        direction: Some(pt(5000, 5000)),
        target: 0,
    };
    let plan = b.plan(&v, &w.field.map, &ids, g).unwrap();
    assert_eq!(plan.slots.len(), ids.len());
    let slow = v.units.iter().map(|u| u.speed).min().unwrap();
    assert!(plan.orders.iter().all(|o| o.op == Op::Move && o.limit == slow));
    let mut esc = plan.escort.unwrap();
    v.tick += 61;
    assert!(esc.advance(&v, &w.field.map).unwrap().is_empty());
    v.units[0].linked = false;
    assert_eq!(esc.advance(&v, &w.field.map).unwrap_err(), "RADIO");
    let adjusted = b.plan(&v, &w.field.map, &ids, g).unwrap();
    assert_eq!(adjusted.skipped, vec![ids[0]]);
    s.escort = Some(esc);
    s.override_orders(&Order::new(Op::Stop).one(ids[0]));
    assert!(s.escort.is_none());
    v.units[1].linked = false;
    assert_eq!(b.plan(&v, &w.field.map, &ids, g).unwrap_err(), "RADIO");
    assert!(known(&v, pt(EDGE + 1, 0)) == 0);
}

// The script receives no map state from the opposing client. It may ask to
// fire only while it actually sees the mark. On loss it may travel to the
// last reported position once. A second observation must not steer the route.
#[test]
fn the_same_mcp_pursuit_cannot_follow_two_different_hidden_paths() {
    use w22_protocol::{
        catalog::defaults,
        math::{Block, Id, Pos},
        state::Wait,
    };
    fn decide(side: &Value, id: Id, enemy: Id, first_loss: bool) -> Vec<Order> {
        let c = side["contacts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == enemy)
            .unwrap();
        if c["visible"] == true {
            return vec![Order::new(Op::Attack).one(id).target(enemy)];
        }
        let last: Pos = serde_json::from_value(c["at"].clone()).unwrap();
        if first_loss {
            vec![Order::new(Op::Move).one(id).at(last)]
        } else {
            vec![]
        }
    }
    fn issue(s: &mut Session, c: &Context<'_>, orders: &[Order]) -> Vec<Order> {
        let args = json!({"tick":c.view.unwrap().tick,"orders":orders});
        let Effect::Submit(issued) = s.call(&call("send_orders", args), c).unwrap() else {
            panic!("no submission")
        };
        assert_eq!(issued, orders);
        issued
    }
    // A friendly centre observes the vehicle from the flank, but a ridge
    // separates the muzzle from the target. Leave the gunner stationary.
    let mut w = World::new(91, 2).unwrap();
    let start = pt(5000, 0);
    let at = pt(-7000, 0);
    let preset = &defaults()[2];
    let parts = w.players[0].allocate(&preset.parts);
    let actor = w.players[0].create_unit(parts, start, 0, &preset.name).unwrap();
    let id = actor.body.id;
    w.units.insert(2, actor);
    let enemy = w.units[3].body.id;
    w.units[3].body.at = at;
    w.players[0].center.at = pt(5000, 24000);
    w.players[1].center.at = pt(-33500, 0);
    w.field.refresh(&w.players);
    let wall = |span| Block::new(9991, pt(-1000, 0), 1200, span, 94000);
    w.field.cover.push(wall(3200));
    w.observe();
    let mut s = Session::default();
    s.role = Role::Pilot;
    let v = w.view(0);
    let c = ctx(&v, &w.field.map);
    let row = data(&mut s, &c, "observe_side", json!({}));
    let shot = decide(&row["side"], id, enemy, false);
    assert_eq!(shot[0].op, Op::Attack);
    assert!(
        !w.field
            .visible(v.unit(id).unwrap().body, w.unit(enemy).unwrap().body)
    );
    let mut off = Order::new(Op::Pursue).one(id);
    off.on = Some(false);
    let orders = issue(&mut s, &c, &[off, shot[0].clone()]);
    assert_eq!(w.advance(&[orders])[0], ["OK", "OK"]);
    for _ in 0..15 {
        w.advance(&[]);
    }
    let gun = w.unit(id).unwrap();
    assert!(gun.queue.iter().any(|q| q.wait == Wait::Cover));
    assert_eq!(gun.shot, 0);
    assert_eq!(gun.rounds(), v.unit(id).unwrap().rounds());

    // Occlude the flank as well, then fork at one identical last sighting.
    *w.field.cover.last_mut().unwrap() = wall(34000);
    w.observe();
    w.advance(&[]);
    let mut other = w.clone();
    let mut peer = Session::default();
    peer.role = Role::Pilot;
    for step in 0..20 {
        let (a, b) = (w.view(0), other.view(0));
        let (ca, cb) = (ctx(&a, &w.field.map), ctx(&b, &other.field.map));
        assert!(!a.contact(enemy).unwrap().visible);
        assert_eq!(a.contact(enemy).unwrap().body.at, at);
        let side = data(&mut s, &ca, "observe_side", json!({}));
        let copy = data(&mut peer, &cb, "observe_side", json!({}));
        assert_eq!(side, copy);
        for name in ["observe_contacts", "observe_units", "order_status"] {
            assert_eq!(
                data(&mut s, &ca, name, json!({})),
                data(&mut peer, &cb, name, json!({}))
            );
        }
        let moves = decide(&side["side"], id, enemy, step == 0);
        assert_eq!(moves, decide(&copy["side"], id, enemy, step == 0));
        if step == 0 {
            let args = json!({"tick":a.tick,"orders":shot});
            assert_eq!(denied(&mut s, &ca, "send_orders", args), "TARGET");
            let args = json!({"tick":a.tick,"orders":[Order::new(Op::Move).one(enemy).at(start)]});
            assert_eq!(denied(&mut s, &ca, "send_orders", args), "OWNERSHIP");
            let left = issue(&mut s, &ca, &moves);
            let right = issue(&mut peer, &cb, &moves);
            let escape = |dy| vec![Order::new(Op::Move).one(enemy).at(at.offset(0, dy))];
            for result in [
                w.advance(&[left, escape(-12000)]),
                other.advance(&[right, escape(12000)]),
            ] {
                assert!(result.iter().all(|receipts| receipts == &["OK"]));
            }
        } else {
            assert!(moves.is_empty());
            w.advance(&[]);
            other.advance(&[]);
        }
    }
    assert_ne!(w.unit(enemy).unwrap().body.at, other.unit(enemy).unwrap().body.at);
    assert_eq!(w.unit(id).unwrap().body.at, other.unit(id).unwrap().body.at);
    assert_ne!(w.unit(id).unwrap().body.at, start);
    assert_eq!(w.unit(id).unwrap().shot, 0);
}

// A real production line and a relay of scouts reveal the lift. The only
// fixture here is the starting inventory. No map flags or units are injected.
#[test]
fn the_same_mcp_plan_builds_a_battery_and_discovers_a_sealed_shaft() {
    use w22_protocol::catalog::{Part::*, defaults};
    let mut w = World::new(482731, 2).unwrap();
    let mut s = Session::default();
    s.role = Role::Pilot;
    let shaft = w.field.map.shafts[2];
    let request = json!({"center":shaft.at,"radius":6});
    let v = w.view(0);
    let c = ctx(&v, &w.field.map);
    assert_eq!(
        data(&mut s, &c, "observe_map", request.clone())["result"]["shafts"],
        json!([])
    );
    let mut bad = defaults()[3].parts.clone();
    bad.remove(5);
    bad.extend([TrackMedium, AntiAir]);
    let invalid = data(&mut s, &c, "plan_assembly", json!({"parts":bad}));
    let issues = invalid["result"]["issues"].as_array().unwrap();
    assert!(
        issues
            .iter()
            .any(|e| e["reason"] == "missing" && e["kind"] == "motor-heavy" && e["count"] == 1)
    );
    assert!(
        issues
            .iter()
            .any(|e| e["reason"] == "excess" && e["kind"] == "track-medium")
    );
    assert!(
        issues
            .iter()
            .any(|e| e["reason"] == "magazine" && e["number"] == 2)
    );
    assert!(invalid["result"]["order"].is_null());
    let policy = json!({"type":"autoScrap","on":true,"threshold":64,"exclude":["hull-l","cpu"]});
    let Effect::Submit(orders) = s
        .call(&call("send_orders", json!({"orders":[policy],"tick":v.tick})), &c)
        .unwrap()
    else {
        panic!()
    };
    w.submit(0, &orders[0]).unwrap();
    w.step();
    let v = w.view(0);
    let c = ctx(&v, &w.field.map);
    let policy = data(&mut s, &c, "observe_workshop", json!({}))["result"]["autoScrap"].clone();
    assert_eq!(
        policy,
        json!({"on":true,"threshold":64,"exclude":["hull-l","cpu"]})
    );
    assert!(!w.view(1).auto_scrap.on);
    let id = v.units.iter().find(|u| u.body.air).unwrap().body.id;
    w.submit(0, &Order::new(Op::Move).one(id).at(pt(-175_000, 202_000)))
        .unwrap();
    let mut target = 0;
    for (i, dest) in [
        pt(-132_000, 186_000),
        pt(-89_000, 171_000),
        pt(-46_000, 155_000),
        pt(-14_000, 144_000),
    ]
    .into_iter()
    .enumerate()
    {
        let mut parts = defaults()[if i == 3 { 2 } else { 0 }].parts.clone();
        if i == 3 {
            parts.extend([GunLight, AmmoLight]);
        }
        let team = &mut w.players[0];
        let supply = team.allocate(&parts);
        team.warehouse.extend(supply.into_iter().rev());
        let v = w.view(0);
        let c = ctx(&v, &w.field.map);
        let plan = data(&mut s, &c, "plan_assembly", json!({"parts":parts}));
        let result = &plan["result"];
        assert!(result["reason"].is_null(), "{result}");
        assert_eq!(result["issues"], json!([]));
        let Effect::Submit(orders) = s
            .call(
                &call("send_orders", json!({"orders":[result["order"]],"tick":v.tick})),
                &c,
            )
            .unwrap()
        else {
            panic!()
        };
        w.submit(0, &orders[0]).unwrap();
        for _ in 0..800 {
            w.step();
        }
        let v = w.view(0);
        assert_eq!(v.units.len(), 3 + i);
        target = v.units.iter().map(|u| u.body.id).max().unwrap();
        w.submit(0, &Order::new(Op::Move).one(target).at(dest)).unwrap();
    }
    for _ in 0..3000 {
        w.step();
    }
    let v = w.view(0);
    let unit = v.unit(target).unwrap();
    assert!(
        unit.linked && unit.body.at.dist(shaft.at) < 20_000,
        "final position {:?}",
        unit.body.at
    );
    let c = ctx(&v, &w.field.map);
    let detail = data(&mut s, &c, "observe_units", json!({"offset":5,"limit":1}));
    let row = &detail["result"]["rows"][0];
    assert_eq!(row["stations"][0]["exposed"], false);
    assert_eq!(row["stations"][1]["exposed"], true);
    assert_ne!(row["stations"][0]["mag"], row["stations"][1]["mag"]);
    let seen = data(&mut s, &c, "observe_map", request);
    assert_eq!(seen["result"]["shafts"], json!([shaft]));
    assert!(v.site(shaft.id).is_none() && v.contact(shaft.id).is_none());
    if let Some(path) = std::env::var_os("W22_SHAFT_VIEW") {
        let file = std::fs::File::create_new(path).unwrap();
        serde_json::to_writer(file, &v).unwrap();
    }
}
