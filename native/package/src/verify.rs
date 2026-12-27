use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};
use w22_protocol::{
    CLIENT_VERSION, VERSION,
    release::{CORE, Manifest, file_hash, hash, limited},
};

pub fn run(program: &Path, arg: &str) -> Result<String> {
    let out = Command::new(program)
        .arg(arg)
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("{} {arg}", program.display()))?;
    ensure!(
        out.status.success(),
        "{} {arg}: {} ({})",
        program.display(),
        String::from_utf8_lossy(&out.stderr),
        out.status
    );
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}
pub fn core(program: &Path) -> Result<String> {
    ensure!(
        run(program, "--version")? == format!("W22NDC core {VERSION}"),
        "Wrong core"
    );
    let health = run(program, "--self-test")?;
    ensure!(
        health.len() == 64 && health.bytes().all(|c| c.is_ascii_hexdigit()),
        "Self-test"
    );
    Ok(health)
}
pub fn mcp(program: &Path) -> Result<Vec<u8>> {
    ensure!(run(program, "--version")? == CLIENT_VERSION, "Wrong adapter");
    let manifest: Value = serde_json::from_str(&run(program, "--list-tools")?)?;
    let tools = manifest["tools"].as_array().context("manifest")?;
    ensure!(!tools.is_empty(), "No MCP tools");
    let mut child = Command::new(program)
        .arg("--stdio")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    {
        let mut stream = child.stdin.take().context("stdin")?;
        for request in [
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"release","version":CLIENT_VERSION}}}),
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}),
        ] {
            writeln!(stream, "{request}")?
        }
    }
    let out = child.wait_with_output()?;
    ensure!(out.status.success(), "MCP process");
    let values = String::from_utf8(out.stdout)?
        .lines()
        .map(serde_json::from_str)
        .collect::<serde_json::Result<Vec<Value>>>()?;
    ensure!(
        values.len() == 2 && values[0]["id"] == 1 && values[1]["id"] == 2,
        "MCP handshake"
    );
    ensure!(
        values[0]["result"]["serverInfo"]["version"] == CLIENT_VERSION,
        "MCP version"
    );
    ensure!(values[1]["result"]["tools"] == manifest["tools"], "MCP manifest");
    let mut bytes = serde_json::to_vec_pretty(&json!({"version":CLIENT_VERSION,"tools":tools}))?;
    bytes.push(b'\n');
    Ok(bytes)
}
pub fn source(root: &Path) -> Result<()> {
    w22_delivery::edition::check(CLIENT_VERSION)?;
    let edition = w22_delivery::edition::artifact(CLIENT_VERSION);
    let re = fs::read_to_string(root.join("README.md"))?;
    let ch = fs::read_to_string(root.join("CHANGELOG.md"))?;
    ensure!(
        re.contains(&format!("/releases/tag/v{edition})"))
            && re.contains(&format!("Клиент {CLIENT_VERSION}"))
            && re.contains(&format!("Ядро {VERSION}"))
            && ch.contains(&format!("## {CLIENT_VERSION} · ядро {VERSION}")),
        "Release version in docs"
    );
    for os in ["win32-x64", "darwin-x64", "darwin-arm64"] {
        ensure!(
            re.contains(&format!(
                "/releases/download/v{edition}/w22ndc-stand-alone-{edition}-{os}.zip"
            )),
            "No download for {os}"
        )
    }
    let tools = limited(&root.join("release/mcp-tools.json"), 2 * 1024 * 1024)?;
    ensure!(
        serde_json::from_slice::<Value>(&tools)?["version"] == CLIENT_VERSION,
        "Published MCP contract"
    );
    Ok(())
}
pub fn bundle(root: &Path, app: &Path, online: bool, publish: bool) -> Result<Value> {
    let dir = app.parent().context("app folder")?;
    let engine = dir.join(CORE);
    let daemon = dir.join(super::MCP);
    ensure!(
        run(app, "--version")? == format!("W22NDC Stand-alone {CLIENT_VERSION}"),
        "Wrong app version"
    );
    let result = run(app, if online { "--check-verified" } else { "--check" })?;
    ensure!(
        result.contains(&format!("network {online}")),
        "Unexpected network state {result}"
    );
    if online {
        let rules = Manifest::check_installed(&engine)?;
        ensure!(rules.check == core(&engine)?, "Self-test mismatch");
        ensure!(run(&engine, "--check")?.contains(&rules.rules), "Core check");
    }
    let schema = mcp(&daemon)?;
    if publish {
        ensure!(
            schema == limited(&root.join("release/mcp-tools.json"), 2 * 1024 * 1024)?,
            "Publish the MCP contract from this release"
        );
    }
    Ok(
        json!({"app":file_hash(app)?,"core":file_hash(&engine)?,"mcp":file_hash(&daemon)?,
        "manifest":hash(&schema),"version":CLIENT_VERSION,"core_version":VERSION,"network":online,"platform":w22_protocol::release::platform()}),
    )
}
