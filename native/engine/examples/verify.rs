use anyhow::{Context, Result, ensure};
use std::{env, fs::File, io::BufWriter};
use w22_core::{
    protocol::orders::Order,
    verification::{FINAL_TICK, FIXTURE, trace},
    world::World,
};

// Offline fault localization uses the public test journal only. There is no
// snapshot endpoint into a running match, a player's profile or a replay.
fn inspect(tick: i64, out: &mut impl std::io::Write) -> Result<()> {
    ensure!((0..=FINAL_TICK).contains(&tick), "Tick out of range");
    let batches = serde_json::from_str::<Vec<(i64, Vec<Vec<Order>>)>>(FIXTURE)?;
    let mut journal = batches.into_iter().peekable();
    let mut w = World::new(482731, 4).map_err(anyhow::Error::msg)?;
    for index in 0..tick {
        if journal.peek().is_some_and(|(t, _)| *t == index) {
            let next = journal.next().unwrap();
            let input = w.input(&next.1);
            ensure!(
                input.iter().flatten().all(|v| v == "OK"),
                "Rejected canonical input at {index}"
            );
        }
        w.step();
        ensure!(w.tick == index + 1, "Trace ended before tick {tick}");
    }
    serde_json::to_writer_pretty(out, &w)?;
    Ok(())
}
fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let path = args.next().context("output path")?;
    let mut out = BufWriter::new(File::create_new(path)?);
    if let Some(tick) = args.next() {
        inspect(tick.to_str().context("numeric tick")?.parse()?, &mut out)?;
    } else {
        let report = trace(&mut out)?;
        println!("{}", serde_json::to_string(&report)?);
    }
    std::io::Write::flush(&mut out)?;
    Ok(())
}
