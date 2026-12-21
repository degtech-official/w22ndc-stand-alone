//! Two local release processes separated by a delayed loopback connection.
//! Only the delivery times vary. TCP bytes stay opaque and in order.
use super::*;
use std::{
    io::Read,
    net::{Shutdown, SocketAddr, TcpStream},
    sync::{Arc, Mutex},
};

#[derive(Default, Clone)]
struct Delay(Arc<Mutex<Option<Instant>>>);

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
            for (due, bytes) in rx {
                thread::sleep(due.saturating_duration_since(Instant::now()));
                let until = *delay.0.lock().unwrap();
                if let Some(t) = until {
                    thread::sleep(t.saturating_duration_since(Instant::now()));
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
    while delivered.contains(&0) {
        ensure!(start.elapsed() < Duration::from_secs(105), "Delivery timed out");
        if sent.is_none() && ticks.iter().all(|&t| t >= 420) {
            let now = Instant::now();
            *link.0.lock().unwrap() = Some(now + Duration::from_millis(1500));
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
                    peak[i] = peak[i].max(unit.train().count());
                    if view.stats.cycles == 1 && unit.train().next().is_none() && unit.cargo.is_empty() {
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
