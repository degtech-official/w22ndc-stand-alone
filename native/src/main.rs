#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod adaptive;
mod audio;
mod bridge;
mod film;
mod profile;
mod scene;
mod ui;
mod window;
use anyhow::Result;

fn run() -> Result<()> {
    let command = std::env::args().nth(1);
    if command.is_none() && w22_delivery::route().unwrap_or(false) {
        return Ok(());
    }
    match command.as_deref() {
        Some("--version") => println!("W22NDC Stand-alone {}", w22_protocol::VERSION),
        Some("--verify-catalog") => {
            let file = std::env::args_os()
                .nth(2)
                .ok_or_else(|| anyhow::anyhow!("catalog.json"))?;
            println!("{}", w22_delivery::inspect_catalog(std::path::Path::new(&file))?);
        }
        Some("--check" | "--check-verified") => {
            let assets = bridge::assets()?;
            for key in ["hero", "orbit", "result"] {
                anyhow::ensure!(
                    assets.join("menu").join(format!("{key}.mjpeg")).is_file(),
                    "Studio"
                )
            }
            let mut runtime = bridge::Bridge::spawn()?;
            let start = std::time::Instant::now();
            let available = loop {
                if let Some(w22_protocol::wire::Response::Home { available, .. }) = runtime.next() {
                    break available;
                }
                anyhow::ensure!(start.elapsed().as_secs() < 30, "Core timeout");
                std::thread::sleep(std::time::Duration::from_millis(20));
            };
            if command.as_deref() == Some("--check-verified") {
                anyhow::ensure!(available, "Network approval missing")
            }
            println!(
                "W22NDC Stand-alone {} offline OK · network {}",
                w22_protocol::VERSION,
                available
            );
        }
        _ => window::run(command.as_deref() == Some("--smoke"))?,
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        let message = format!("{e:#}");
        eprintln!("{message}");
        if let Ok(dir) = w22_protocol::user::data() {
            let _ = profile::atomic(&dir, "launch.log", message.as_bytes());
        }
        std::process::exit(1)
    }
}
