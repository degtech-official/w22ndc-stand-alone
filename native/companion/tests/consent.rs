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
