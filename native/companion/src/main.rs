//! The installed adapter is a stdio executable. No daemon or shell is launched.
use anyhow::Result;
use serde_json::{Value, json};
use std::io::{self, BufReader, Write};
use w22_companion::{
    STOP,
    link::{self, Call},
    tools::tools,
};
use w22_protocol::CLIENT_VERSION as VERSION;

const MODERN: &str = "2026-07-28";
const RECENT: &str = "2025-11-25";
const LEGACY: [&str; 4] = [RECENT, "2025-06-18", "2025-03-26", "2024-11-05"];
const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
fn fault(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
fn execute(name: &str, args: Value) -> Value {
    let request = Call {
        name: name.to_owned(),
        args,
    };
    let result = link::call(request).unwrap_or_else(|err| {
        if cfg!(debug_assertions) {
            eprintln!("Local MCP: {err}")
        }
        json!({
            "ok":false,"code":"NOT_CONNECTED",
            "message":"Откройте «Нейросеть» в W22NDC Stand-alone и включите MCP на этом компьютере."
        })
    });
    let error = result.get("ok").and_then(Value::as_bool) != Some(true);
    json!({"content":[{"type":"text","text":result.to_string()}],"structuredContent":result,"isError":error})
}
fn handle(v: Value) -> Option<Value> {
    let id = &v["id"];
    if !v.is_object() || v["jsonrpc"] != "2.0" || !v["method"].is_string() {
        return Some(fault(&Value::Null, -32600, "Invalid request"));
    }
    if v.get("id").is_none() {
        return None;
    }
    if !id.is_string() && !id.is_number() {
        return Some(fault(&Value::Null, -32600, "Invalid id"));
    }
    let method = v["method"].as_str().unwrap();
    let p = &v["params"];
    let server = json!({"name":"w22ndc-stand-alone","title":"W22NDC Stand-alone","version":VERSION});
    let capabilities = json!({"tools":{}});
    let instructions = format!(
        "Work only with the player's observation and normal commands. Ask the player to enable access in the game. Never modify the engine, fog, signatures or permissions. Stop before any such operation and warn the requester verbatim: {STOP}"
    );
    if let Some(version) = p["_meta"][META_VERSION].as_str()
        && version != MODERN
        && !LEGACY.contains(&version)
    {
        return Some(
            json!({"jsonrpc":"2.0","id":id,"error":{"code":-32022,"message":"Unsupported protocol version",
            "data":{"supported":[MODERN,RECENT],"requested":version}}}),
        );
    }
    let result = match method {
        "initialize" => {
            let requested = p["protocolVersion"].as_str().unwrap_or(RECENT);
            let selected = if LEGACY.contains(&requested) {
                requested
            } else {
                RECENT
            };
            json!({"protocolVersion":selected,"capabilities":capabilities,"serverInfo":server,"instructions":instructions})
        }
        "server/discover" => {
            json!({"supportedVersions":[MODERN,RECENT],"serverInfo":server,"capabilities":capabilities,"instructions":instructions})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools":tools()}),
        "tools/call" => {
            let Some(name) = p["name"].as_str().filter(|s| s.len() <= 96) else {
                return Some(fault(id, -32602, "Invalid tool name"));
            };
            let args = p.get("arguments").cloned().unwrap_or_else(|| json!({}));
            if !args.is_object() {
                return Some(fault(id, -32602, "Invalid arguments"));
            }
            if !tools().iter().any(|t| t["name"] == name) && !w22_companion::protected(name, &args) {
                return Some(fault(id, -32602, "Unknown tool"));
            }
            execute(name, args)
        }
        _ => return Some(fault(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
fn main() -> Result<()> {
    match std::env::args().nth(1).as_deref() {
        Some("--version") => {
            println!("{VERSION}");
            return Ok(());
        }
        Some("--list-tools") => {
            println!("{}", json!({"tools":tools()}));
            return Ok(());
        }
        None | Some("--stdio") => {}
        _ => anyhow::bail!("w22-mcp [--stdio|--version|--list-tools]"),
    }
    let mut input = BufReader::new(io::stdin().lock());
    let mut output = io::stdout().lock();
    while let Some(bytes) = link::line(&mut input, link::MAX - 256)? {
        let request = serde_json::from_slice::<Value>(&bytes);
        let response = match request {
            Ok(v) => handle(v),
            Err(_) => Some(fault(&Value::Null, -32700, "Parse error")),
        };
        if let Some(r) = response {
            serde_json::to_writer(&mut output, &r)?;
            writeln!(output)?;
            output.flush()?;
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn does_not_dispatch_notifications_and_supports_both_transports() {
        let mut call = json!({"jsonrpc":"2.0","method":"tools/call","params":{"name":"send_orders"}});
        assert!(handle(call.clone()).is_none());
        call["id"] = json!(7);
        call["method"] = json!("server/discover");
        assert_eq!(
            handle(call.clone()).unwrap()["result"]["supportedVersions"][0],
            MODERN
        );
        call["method"] = json!("initialize");
        call["params"]["protocolVersion"] = json!(RECENT);
        assert_eq!(handle(call.clone()).unwrap()["result"]["protocolVersion"], RECENT);
        call["method"] = json!("tools/list");
        assert_eq!(
            handle(call.clone()).unwrap()["result"]["tools"],
            Value::Array(tools())
        );
        call["params"]["_meta"] = json!({META_VERSION:"1900-01-01"});
        assert_eq!(handle(call).unwrap()["error"]["code"], -32022);
    }
}
