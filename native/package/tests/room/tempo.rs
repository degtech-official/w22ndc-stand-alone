//! Measure what actually arrives at the players before adding delays or a
//! link outage. Check the sequence, not a platform-specific wall-clock limit.
use super::{Client, start_room};
use anyhow::{Context, Result, ensure};
use std::time::{Duration, Instant};
use w22_protocol::{math::BATCH, wire::Request};

const SEED: &str = "482731";
const SAMPLES: usize = 80;

fn time_player(client: &Client) -> Result<[Duration; SAMPLES]> {
    let mut tick = client.frame(|v| v.tick >= 30)?.tick;
    ensure!(tick == 30);
    let mut last = Instant::now();
    let mut samples = [Duration::ZERO; SAMPLES];
    for delay in &mut samples {
        let v = client.frame(|v| v.tick > tick)?;
        let now = Instant::now();
        ensure!(
            v.tick == tick + BATCH && v.side == client.id && v.finished.is_none(),
            "Invalid update for side {} at tick {} after {tick}",
            client.id,
            v.tick
        );
        *delay = now.duration_since(last);
        last = now;
        tick = v.tick;
    }
    Ok(samples)
}

fn report(mode: &str, mut intervals: [Duration; SAMPLES]) {
    let seconds = intervals.iter().sum::<Duration>().as_secs_f64();
    intervals.sort_unstable();
    let ms = |d: Duration| d.as_secs_f64() * 1000.;
    let ticks = SAMPLES as i64 * BATCH;
    println!(
        "TEMPO {mode}: {ticks} ticks in {seconds:.3}s, {:.2} simulated Hz, p50 {:.2} p95 {:.2} max {:.2} ms",
        ticks as f64 / seconds,
        ms(intervals[SAMPLES / 2]),
        ms(intervals[(SAMPLES * 95).div_ceil(100) - 1]),
        ms(intervals[SAMPLES - 1]),
    );
}

#[test]
#[ignore = "Requires freshly unpacked approved platform binaries"]
fn approved_rooms_tempo() -> Result<()> {
    let path = std::env::var_os("W22_RELEASE_CORE").context("W22_RELEASE_CORE")?;
    let path = std::fs::canonicalize(path)?;
    let mut practice = Client::new(&path, 0)?;
    practice.send(Request::Local {
        name: "Игрок".into(),
        seed: SEED.into(),
        count: 2,
    })?;
    practice.room(|r| r.can_start)?;
    practice.send(Request::Start)?;
    report("local", time_player(&practice)?);
    drop(practice);

    let mut room = start_room(&path, 2, SEED)?;
    let second = room.pop().context("missing guest")?;
    let guest = std::thread::spawn(move || {
        let intervals = time_player(&second);
        (second, intervals)
    });
    let local = time_player(&room[0]);
    // Keep both processes connected until the last frame arrives at both.
    let (_guard, other) = guest.join().expect("guest reader");
    report("TCP-1", local?);
    report("TCP-2", other?);
    Ok(())
}
