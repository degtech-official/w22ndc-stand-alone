//! Public stdio contract. All stateful operations are routed to the running
//! client, which checks current permissions again before doing any work.
use serde_json::{Value, json};
use w22_protocol::{catalog::PARTS, orders::Op};

fn obj(fields: Value, required: &[&str]) -> Value {
    json!({"type":"object","properties":fields,"required":required,"additionalProperties":false})
}
fn string(max: usize) -> Value {
    json!({"type":"string","minLength":1,"maxLength":max})
}
fn integer(min: i64, max: i64) -> Value {
    json!({"type":"integer","minimum":min,"maximum":max})
}
fn choices(values: Value) -> Value {
    json!({"type":"string","enum":values})
}
fn array(item: Value, min: usize, max: usize) -> Value {
    json!({"type":"array","minItems":min,"maxItems":max,"items":item})
}
fn tool(name: &str, description: &str, input: Value, read_only: bool) -> Value {
    json!({"name":name,"description":description,"inputSchema":input,
        "annotations":{"readOnlyHint":read_only,"destructiveHint":!read_only,"openWorldHint":false}})
}
fn coord() -> Value {
    integer(-384000, 384000)
}
fn point() -> Value {
    obj(json!({"x":coord(),"y":coord()}), &["x", "y"])
}
fn id() -> Value {
    integer(1, 2147483647)
}
fn part() -> Value {
    choices(json!(PARTS.as_slice()))
}
fn order() -> Value {
    let allowed: Vec<_> = Op::ALL.into_iter().filter(|x| *x != Op::Resign).collect();
    obj(
        json!({
            "type":choices(json!(allowed)),"units":array(id(),1,420),"x":coord(),"y":coord(),
            "station":integer(1,w22_protocol::catalog::Hull::L.gun_limit() as i64),
            "z":integer(0,24000),"targetPart":id(),"points":integer(1,1920),
            "metal":integer(0,1000000),"electronics":integer(0,1000000),
            "target":id(),"item":id(),"command":id(),"job":id(),"append":{"type":"boolean"},
            "threshold":integer(1,100),"exclude":array(part(),0,PARTS.len()),
            "limit":integer(1,8000),"filter":array(part(),0,PARTS.len()),"repeat":{"type":"boolean"},
            "on":{"type":"boolean"},"kind":part(),"items":array(id(),1,32),"name":string(40)
        }),
        &["type"],
    )
}
fn program() -> Value {
    let filters = choices(json!([
        "all",
        "idle",
        "air",
        "ground",
        "armed",
        "harvesters",
        "damaged",
        "lowEnergy",
        "emptyMagazine",
        "withCargo"
    ]));
    let simple = choices(json!([
        "move",
        "attackMove",
        "patrol",
        "attack",
        "guard",
        "collect",
        "inspect",
        "pursue",
        "autoFire",
        "repeat",
        "stop",
        "hold",
        "scan",
        "reload",
        "deliver",
        "return",
        "formation",
        "repair",
        "supply"
    ]));
    let step = obj(
        json!({"action":simple,"select":filters,"on":{"type":"boolean"},
        "shape":choices(json!(["wedge","column","line","square"])),
        "gap":integer(1,30),"wait":{"type":"boolean"},"offset":point()}),
        &["action"],
    );
    let pixel = array(integer(0, 24), 2, 2);
    obj(
        json!({
            "id":string(24),"label":string(14),"hint":string(118),"key":string(7),
            "icon":array(array(pixel,2,20),1,6),"steps":array(step,1,8)
        }),
        &["id", "label", "hint", "icon", "steps"],
    )
}
fn patch() -> Value {
    let themes = choices(json!(["ocean", "ember", "mint", "violet", "amber"]));
    let heading = choices(json!([
        "events",
        "cargo",
        "integrity",
        "energy",
        "production",
        "none"
    ]));
    obj(
        json!({
            "base":integer(0,9007199254740991),
            "add":array(program(),1,6),"remove":array(string(24),1,6),
            "theme":themes,"monitor":heading,
            "mapSide":choices(json!(["left","right"])),
            "preset":obj(json!({"id":string(24),"name":string(40),"parts":array(part(),1,32)}),&["id","name","parts"])
        }),
        &["base"],
    )
}
pub fn tools() -> Vec<Value> {
    let none = || obj(json!({}), &[]);
    let page = || obj(json!({"offset":integer(0,1000000),"limit":integer(1,100)}), &[]);
    vec![
        tool(
            "observe_side",
            "Current role, side, tick, deployment (corners and colors indexed by side), controls, resources, own units (autoCollect is the shared setting, null without a working manipulator), observed objects, visible aim circles and local air-defense locks. In multiplayer crew gives your seat, observer status, own commanders, votes and last accepted orders. No invitation codes.",
            none(),
            true,
        ),
        tool(
            "observe_units",
            "Own units, parts, cargo, tasks, radio and autoCollect as in observe_side. stations carries each gun, magazine, aim, target, condition and rounds. totalRounds counts installed magazines. systems.last_hit.detonations lists blasts. program.assisted marks a trip chosen by automatic collection. body.trailer leads wagons. Use deliver at the workshop. detachTrain in the field makes each cart a separate one-item pile. Paged.",
            page(),
            true,
        ),
        tool(
            "observe_contacts",
            "Only current contacts and last known reports with installed component IDs. Use visible=true to choose targets. A visible collector can show loading (reach, lifted tick, open bed), never its cargo or orders.",
            page(),
            true,
        ),
        tool(
            "observe_piles",
            "Known deposits, inspection results and salvage. visible is current locator coverage. A stored observation or a gripper report alone does not start automatic collection.",
            page(),
            true,
        ),
        tool(
            "observe_map",
            "A window of the observed terrain. Centre x/y in mm and radius in 3 m cells. Unknown cells are null. Explored sealed shafts are solid terrain with no available actions.",
            obj(
                json!({"center":point(),"radius":integer(1,32)}),
                &["center", "radius"],
            ),
            true,
        ),
        tool(
            "observe_workshop",
            "Owned warehouse, construction, resources, lines, doors and rally point. Reception lists ground carts, occupied berths, flights, pickup and arrival ticks. Two carriers per line, vehicle beds first. Items become available on arrival. autoScrap is shared by the side. Jobs flagged automatic can be cancelled to stop it.",
            page(),
            true,
        ),
        tool(
            "list_parts",
            "Part names and purpose, allowed targets, assembly requirements, frame.guns (including the primary), costs and known order formats. Tracks are interchangeable by size. S needs 2 track-light, M 2 track-medium, L 4 track-large for a tracked drive.",
            none(),
            true,
        ),
        tool(
            "list_presets",
            "Personal blueprints, including edits made outside this match.",
            none(),
            true,
        ),
        tool(
            "plan_assembly",
            "Preview an assembly without ordering. Inspect issues for missing or excess parts, limits and unmatched guns. First gun is primary. Each gun takes the first free compatible magazine in blueprint order. Supply inventory IDs to pin every part.",
            obj(
                json!({"parts":array(part(),1,32),"items":array(id(),1,32)}),
                &["parts"],
            ),
            true,
        ),
        tool(
            "send_orders",
            "Full control only. Normal player orders, in input order. Use units for unit commands, target for a known object, x and y in mm for a point, z for absolute altitude. Use optional station (1 = main) for attack, salvo or reload. Omit for all compatible barrels on attack and salvo. autoScrap accepts on, threshold (strictly below, percent), and exclude (part types). Omitted settings persist. Consult list_parts for per-order fields. Review receipts with order_status.",
            obj(
                json!({"orders":array(order(),1,32),"tick":integer(0,i64::MAX)}),
                &["orders", "tick"],
            ),
            false,
        ),
        tool(
            "order_status",
            "Personal receipts, own crew including order authors, observed results and events. COMMAND_CONFLICT means a teammate already used the same device in this window. Observers cannot issue orders. PARKED leaves carts, LIFTED frees the vehicle, DELIVERED or UNLOADED means stock received. BERTH and CARRIER resume automatically.",
            none(),
            true,
        ),
        tool(
            "set_auto_collect",
            "Full control only. Enable or disable automatic trips for your collectors. Shared by all commanders. Enabled initially on collectors, off on combat units equipped with manipulators. Use a recent observation tick. Read autoCollect again after synchronization. Does not cancel a manual trip.",
            obj(
                json!({"units":array(id(),1,420),"enabled":{"type":"boolean"},"tick":integer(0,i64::MAX)}),
                &["units", "enabled", "tick"],
            ),
            false,
        ),
        tool(
            "set_group",
            "Assign your own units to a control group. An empty list clears it. Full control only.",
            obj(
                json!({"slot":integer(0,9),"units":array(id(),0,420)}),
                &["slot", "units"],
            ),
            false,
        ),
        tool(
            "suggest",
            "Offer a plan and optional route. The user must confirm to issue any proposed orders.",
            obj(
                json!({"message":string(240),"points":array(point(),0,24),"orders":array(order(),0,16)}),
                &["message"],
            ),
            false,
        ),
        tool(
            "read_client",
            "Local controls, selected units, revision, free hotkeys, customization grants and examples. Saving status for this match is read-only. Only a player can save, consent to a network save or restore a game. No file or arbitrary code access.",
            none(),
            true,
        ),
        tool(
            "validate_client",
            "Check a proposed local customization on side observations. Does not publish or issue orders. Icon points are line strips in a 24×24 grid.",
            patch(),
            true,
        ),
        tool(
            "change_client",
            "Apply a validated personal interface change. Requires an edit grant. Actions only run on a human gesture. No engine or permission changes.",
            patch(),
            false,
        ),
        tool(
            "undo_client",
            "Restore the previous client revision without undoing accepted orders.",
            obj(json!({"base":integer(0,9007199254740991)}), &["base"]),
            false,
        ),
    ]
}

/// Validate exactly the restricted JSON Schema subset we publish. Objects are
/// closed, even inside arrays. Semantic checks are still required afterwards.
pub fn accepts(name: &str, args: &Value) -> bool {
    static CONTRACT: std::sync::OnceLock<Vec<Value>> = std::sync::OnceLock::new();
    CONTRACT
        .get_or_init(tools)
        .iter()
        .find(|t| t["name"] == name)
        .is_some_and(|t| conforms(&t["inputSchema"], args))
}
fn conforms(s: &Value, v: &Value) -> bool {
    match s["type"].as_str() {
        Some("object") => v.as_object().is_some_and(|keys| {
            s["required"].as_array().is_some_and(|r| {
                r.iter()
                    .all(|key| key.as_str().is_some_and(|name| keys.contains_key(name)))
            }) && keys
                .iter()
                .all(|(k, f)| s["properties"].get(k).is_some_and(|child| conforms(child, f)))
        }),
        Some("array") => v.as_array().is_some_and(|a| {
            (s["minItems"].as_u64().unwrap()..=s["maxItems"].as_u64().unwrap()).contains(&(a.len() as u64))
                && a.iter().all(|child| conforms(&s["items"], child))
        }),
        Some("integer") => v
            .as_i64()
            .is_some_and(|n| (s["minimum"].as_i64().unwrap()..=s["maximum"].as_i64().unwrap()).contains(&n)),
        Some("boolean") => v.is_boolean(),
        Some("string") => v.as_str().is_some_and(|text| {
            if let Some(values) = s["enum"].as_array() {
                values.contains(v)
            } else {
                w22_protocol::orders::clean(text, s["maxLength"].as_u64().unwrap() as usize)
            }
        }),
        _ => false,
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn one_list_no_privilege_grants() {
        let list = super::tools();
        let names =
            std::collections::BTreeSet::<_>::from_iter(list.iter().map(|x| x["name"].as_str().unwrap()));
        assert_eq!(names.len(), list.len());
        assert!(!serde_json::to_string(&list).unwrap().contains("\"resign\""));
        assert!(!names.contains("set_role"));
    }
}
