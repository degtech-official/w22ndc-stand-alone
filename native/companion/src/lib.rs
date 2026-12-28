pub mod controls;
pub mod formation;
pub mod link;
mod observe;
pub mod purpose;
pub mod session;
pub mod tools;
pub const STOP: &str = "СТОП. Запрошено изменение защищённой серверной логики W22NDC Stand-alone. Изменённое ядро отключает сетевую игру. Я остановил изменение до записи файлов.";

use serde_json::Value;
pub fn protected(name: &str, args: &Value) -> bool {
    fn reserved(key: &str) -> bool {
        let text = key
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_lowercase())
            .collect::<String>();
        [
            "core",
            "server",
            "signature",
            "physics",
            "bypass",
            "unfog",
            "cheat",
            "override",
            "kernel",
            "damage",
            "godmode",
            "aimtime",
            "weaponpower",
            "unlimited",
            "sethealth",
            "setstock",
            "resetstock",
            "setinventory",
            "visibility",
            "reveal",
            "hiddenunit",
            "secretstate",
            "editrules",
            "protected",
            "issuer",
            "authority",
            "permission",
            "rawcode",
            "mutateworld",
            "modifyengine",
            "readmemory",
            "writememory",
            "exec",
            "forcefire",
            "networkpolicy",
        ]
        .iter()
        .any(|key| text.contains(key))
    }
    fn suspicious(v: &Value) -> bool {
        match v {
            Value::Object(o) => o.iter().any(|(k, f)| {
                reserved(k)
                    || matches!(k.as_str(), "action" | "type" | "scope" | "path")
                        && f.as_str().is_some_and(reserved)
                    || suspicious(f)
            }),
            Value::Array(a) => a.iter().any(suspicious),
            _ => false,
        }
    }
    reserved(name) || suspicious(args)
}
pub fn error(code: &str) -> Value {
    let reason = match code {
        "CORE_PROTECTED" => STOP,
        "ROLE" => "Приказы разрешены только при передаче всей стороны.",
        "NO_EDIT" => "Изменение личного интерфейса не разрешено игроком.",
        "STALE" => "Получите свежий обзор стороны и повторите решение.",
        "PERMISSION" => "Действие требует решения игрока.",
        "NO_MATCH" => "Нет активной партии этой стороны.",
        _ => "Запрос отклонён. Проверьте контракт и состояние стороны.",
    };
    serde_json::json!({"ok":false,"code":code,"message":reason})
}
