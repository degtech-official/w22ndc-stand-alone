//! Two local release processes separated by a delayed loopback connection.
//! Only the delivery times vary. TCP bytes stay opaque and in order.
use super::*;
use std::{
    io::Read,
    net::{Shutdown, SocketAddr, TcpStream},
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Timing {
    count: u64,
    excess: Duration,
    maximum: Duration,
}

#[derive(Default, Clone)]
struct Delay {
    until: Arc<Mutex<Option<Instant>>>,
    stats: Arc<Mutex<Timing>>,
}

// This clock belongs only to the loopback test. Some macOS runners
// group 20 ms sleeps into 100 ms wake-ups. Do not silently add those
// extra milliseconds to every leg of the simulated network.
#[derive(Default)]
struct RelayClock {
    margin: Duration,
}

impl RelayClock {
    fn wait(&mut self, due: Instant) {
        let start = Instant::now();
        let budget = due.saturating_duration_since(start);
        let nap = budget.saturating_sub(self.margin);
        self.margin = self.margin.saturating_sub(Duration::from_micros(250));
        if !nap.is_zero() {
            thread::sleep(nap);
            let extra = start.elapsed().saturating_sub(nap);
            // Wake earlier only after observing substantial oversleep.
            // Recheck the estimate as scheduling changes.
            if extra > Duration::from_millis(2) {
                self.margin = self.margin.max(extra.min(Duration::from_millis(26)));
            }
        }
        while Instant::now() < due {
            thread::yield_now();
        }
    }
}

impl Delay {
    fn connect(&self, address: SocketAddr) -> Result<SocketAddr> {
        ensure!(address.ip().is_loopback());
        let local = TcpListener::bind("127.0.0.1:0")?;
        let endpoint = local.local_addr()?;
        let delay = self.clone();
        thread::spawn(move || -> std::io::Result<()> {
            let (guest, _) = local.accept()?;
            drop(local);
            let host = TcpStream::connect_timeout(&address, Duration::from_secs(3))?;
            guest.set_nodelay(true)?;
            host.set_nodelay(true)?;
            delay.pipe(guest.try_clone()?, host.try_clone()?);
            delay.pipe(host, guest);
            Ok(())
        });
        Ok(endpoint)
    }

    fn pipe(&self, mut source: TcpStream, mut sink: TcpStream) {
        let delay = self.clone();
        let (tx, rx) = mpsc::sync_channel::<(Instant, Vec<u8>)>(64);
        thread::spawn(move || {
            // Read while the writer waits, so the simulated latency is
            // measured from ingress rather than added for every TCP read.
            let mut buffer = [0; 8192];
            let mut schedule = [18, 19, 24, 21, 26, 22, 18, 23].into_iter().cycle();
            while let Ok(n) = source.read(&mut buffer) {
                if n == 0 {
                    break;
                }
                let due = Instant::now() + Duration::from_millis(schedule.next().unwrap());
                if tx.send((due, buffer[..n].to_vec())).is_err() {
                    break;
                }
            }
        });
        thread::spawn(move || {
            let mut timer = RelayClock::default();
            for (due, bytes) in rx {
                timer.wait(due);
                let until = *delay.until.lock().unwrap();
                if let Some(t) = until.filter(|&t| due < t) {
                    thread::sleep(t.saturating_duration_since(Instant::now()));
                } else {
                    let late = due.elapsed();
                    let mut stats = delay.stats.lock().unwrap();
                    stats.count += 1;
                    stats.excess += late;
                    stats.maximum = stats.maximum.max(late);
                }
                if sink.write_all(&bytes).is_err() {
                    break;
                }
            }
            let _ = sink.shutdown(Shutdown::Write);
        });
    }
}

#[test]
#[ignore = "Two approved clients, real time and interrupted loopback delivery"]
fn approved_rooms_queued_traffic() -> Result<()> {
    let path = std::env::var_os("W22_RELEASE_CORE").context("W22_RELEASE_CORE")?;
    let path = std::fs::canonicalize(path)?;
    let link = Delay::default();
    let mut peers = start_routed(&path, 2, "482731", |address| link.connect(address))?;
    let mut scouts = [0; 2];
    let start = Instant::now();
    for p in &mut peers {
        let v = p.frame(|_| true)?;
        ensure!(v.side == p.id && v.units.len() == 2);
        let supply = v
            .piles
            .iter()
            .find(|p| p.label == "Связь и шасси")
            .context("Missing pile")?;
        scouts[p.id] = v.units[1].body.id;
        p.input(
            1,
            Order {
                repeat: Some(false),
                ..Order::new(Op::Collect).one(v.units[0].body.id).target(supply.id)
            },
        )?;
        p.receipt(1, "OK")?;
    }
    let mut ticks = [0; 2];
    let mut pause = [false; 2];
    let mut resumed = [false; 2];
    let mut sent = None;
    let mut scanned = [false; 2];
    let mut received = [false; 2];
    let mut peak = [0; 2];
    let mut timed = [Duration::ZERO; 2];
    let mut delivered = [0; 2];
    let mut stored = [0; 2];
    let mut cargo = [0; 2];
    let timing = || {
        let stats = link.stats.lock().unwrap();
        let mean = stats.excess.div_f64(stats.count.max(1) as f64);
        format!(
            "{} chunks, mean overrun {mean:?}, max {:?}",
            stats.count, stats.maximum
        )
    };
    while delivered.contains(&0) {
        ensure!(
            start.elapsed() < Duration::from_secs(105),
            "Delivery timed out at ticks {ticks:?}, resumed {resumed:?}, receipts {received:?}, \
             scans {scanned:?}, cargo {cargo:?}, delivered {delivered:?}, {}",
            timing()
        );
        if sent.is_none() && ticks.iter().all(|&t| t >= 420) {
            let now = Instant::now();
            *link.until.lock().unwrap() = Some(now + Duration::from_millis(1500));
            sent = Some(now);
        }
        for p in &mut peers {
            let i = p.id;
            let response = match p.messages.recv_timeout(Duration::from_millis(50)) {
                Ok(msg) => msg?,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => bail!("Peer {i} lost"),
            };
            match response {
                Response::State {
                    paused: true,
                    waiting,
                    ..
                } if !waiting.is_empty() && !pause[i] => {
                    ensure!(sent.is_some());
                    pause[i] = true;
                    // Submit an ordinary order from each user during the stall.
                    p.input(2, Order::new(Op::Scan).one(scouts[i]))?;
                }
                Response::Receipt { number, code } => {
                    ensure!(
                        number == 2 && !received[i] && code == "OK",
                        "Order {number} {code}"
                    );
                    received[i] = true;
                }
                Response::Frame { view } => {
                    ensure!(view.tick >= ticks[i] && view.side == i && view.finished.is_none());
                    ensure!(view.defeated.is_empty());
                    if pause[i] && !resumed[i] && view.tick > ticks[i] {
                        timed[i] = sent.unwrap().elapsed();
                        ensure!(timed[i] >= Duration::from_millis(1500));
                        resumed[i] = true;
                    }
                    ticks[i] = view.tick;
                    scanned[i] |= view.units[1].scan_at > 0;
                    let unit = &view.units[0];
                    cargo[i] = unit.cargo.len();
                    peak[i] = peak[i].max(unit.train().count());
                    if view.stats.cycles == 1
                        && view.reception.flights.is_empty()
                        && view.reception.parked.is_empty()
                        && unit.train().next().is_none()
                        && unit.cargo.is_empty()
                    {
                        delivered[i] = view.stats.gathered;
                        stored[i] = view.warehouse.len();
                    }
                }
                Response::Alert { code, .. } => bail!("Peer {i} alert {code}"),
                Response::Home { .. } => bail!("Unexpected disconnect"),
                _ => {}
            }
        }
    }
    ensure!(resumed == [true; 2] && scanned == [true; 2] && received == [true; 2]);
    for i in 0..2 {
        ensure!(peak[i] > 0 && stored[i] as i64 == delivered[i]);
    }
    let wall = start.elapsed();
    eprintln!("Delay outside the planned pause: {}", timing());
    peers[0].input(3, Order::new(Op::Resign))?;
    let mut result = None;
    for p in &peers {
        let end = p.frame(|v| v.finished.is_some())?.finished.unwrap();
        ensure!(!end.incomplete && end.winner == Some(1));
        ensure!(end.stats[p.id].gathered == delivered[p.id] && end.stats[p.id].cycles == 1);
        ensure!(result.get_or_insert_with(|| end.clone()) == &end);
    }
    eprintln!(
        "Both resumed after {timed:?}. Stock {stored:?} at ticks {ticks:?} in {wall:?}. Same result on tick {}",
        result.unwrap().tick
    );
    Ok(())
}
