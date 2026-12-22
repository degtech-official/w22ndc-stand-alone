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

// Disconnect only the first guest's original connection to the creator.
// The other links and all three signed processes remain untouched.
#[test]
#[ignore = "Three approved processes and a real loopback disconnection"]
fn approved_rooms_three_sides_recover_their_pace() -> Result<()> {
    use super::{Op, Order, TcpListener, mpsc, start_routed, thread};
    use std::net::{Shutdown, TcpStream};
    let path = std::env::var_os("W22_RELEASE_CORE").context("W22_RELEASE_CORE")?;
    let (ends, opened) = mpsc::sync_channel(1);
    let mut first = Some(ends);
    let mut peers = start_routed(&std::fs::canonicalize(path)?, 3, SEED, |host| {
        let Some(tx) = first.take() else { return Ok(host) };
        ensure!(host.ip().is_loopback());
        let proxy = TcpListener::bind("127.0.0.1:0")?;
        let port = proxy.local_addr()?;
        thread::spawn(move || -> std::io::Result<()> {
            let (mut a, _) = proxy.accept()?;
            drop(proxy);
            let mut b = TcpStream::connect_timeout(&host, Duration::from_secs(3))?;
            a.set_nodelay(true)?;
            b.set_nodelay(true)?;
            if tx.send((a.try_clone()?, b.try_clone()?)).is_err() {
                return Ok(());
            }
            let (mut c, mut d) = (b.try_clone()?, a.try_clone()?);
            thread::spawn(move || std::io::copy(&mut c, &mut d));
            std::io::copy(&mut a, &mut b)?;
            Ok(())
        });
        Ok(port)
    })?;
    let (guest, host) = opened.recv_timeout(Duration::from_secs(3))?;
    let drone = peers[1].frame(|v| v.tick >= 6)?.units[1].body.id;
    let sample = |from: i64, clients: &[Client]| -> Result<(Duration, f64)> {
        let mut last = Instant::now();
        let mut steps = Vec::new();
        for i in 0..=24 {
            let goal = from + i * BATCH;
            for p in clients {
                let v = p.frame(|v| v.tick >= goal)?;
                ensure!(v.tick == goal && v.side == p.id && v.finished.is_none());
                ensure!(v.defeated.is_empty());
            }
            if i != 0 {
                steps.push(last.elapsed());
            }
            last = Instant::now();
        }
        let seconds = steps.iter().sum::<Duration>().as_secs_f64();
        steps.sort_unstable();
        Ok((steps[steps.len() / 2], (24 * BATCH) as f64 / seconds))
    };
    let (baseline, before) = sample(30, &peers)?;
    let cut = Instant::now();
    guest.shutdown(Shutdown::Both)?;
    host.shutdown(Shutdown::Both)?;
    peers[1].input(1, Order::new(Op::Scan).one(drone))?;
    peers[1].receipt(1, "OK")?;
    let view = peers[1].frame(|v| v.units[1].scan_at > 0)?;
    let delay = cut.elapsed();
    let (median, after) = sample(view.tick + 5 * BATCH, &peers)?;
    eprintln!(
        "RESTORED three sides: {before:.2} -> {after:.2} simulated Hz, scan in {delay:?}, median {baseline:?} -> {median:?}"
    );
    // Compare steady intervals on this machine. A split route previously
    // fell back to two 400 ms heartbeats for every 100 ms of play.
    ensure!(median <= baseline.max(Duration::from_millis(100)) * 3);
    for p in &mut peers[1..] {
        p.input(2, Order::new(Op::Resign))?;
    }
    let mut common = None;
    for p in &peers {
        let end = p.frame(|v| v.finished.is_some())?.finished.unwrap();
        ensure!(!end.incomplete && end.winner == Some(0));
        ensure!(*common.get_or_insert_with(|| end.clone()) == end);
    }
    Ok(())
}
