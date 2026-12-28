//! Exercise the unmodified executables extracted from a signed release.
//! Only the public desktop process interface and loopback TCP are used.
use anyhow::{Context, Result, bail, ensure};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;
use w22_protocol::{
    VERSION,
    orders::{Op, Order},
    state::View,
    wire::{Request, Response, Room},
};

const SEED: &str = "18446744073709551615";

struct Client {
    id: usize,
    process: Child,
    messages: Receiver<Result<Response>>,
    directory: std::sync::Arc<TempDir>,
}
impl Client {
    fn new(path: &Path, id: usize) -> Result<Self> {
        Self::open(path, id, std::sync::Arc::new(tempfile::tempdir()?))
    }
    fn open(path: &Path, id: usize, home: std::sync::Arc<TempDir>) -> Result<Self> {
        let mut process = Command::new(path)
            .arg("--stdio")
            .current_dir(path.parent().unwrap())
            .env("LOCALAPPDATA", home.path())
            .env("HOME", home.path())
            .env("W22_TEST_PROFILE", home.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let reader = BufReader::new(process.stdout.take().unwrap());
        let (send, messages) = mpsc::sync_channel(24);
        thread::spawn(move || {
            let mut view_cache = w22_protocol::snapshot::Cache::default();
            for line in reader.lines() {
                let evt = line.map_err(anyhow::Error::from).and_then(|line| {
                    let mut response = serde_json::from_str::<Response>(&line)?;
                    match &mut response {
                        Response::Frame { view } => {
                            view_cache.unpack(view).map_err(|why| anyhow::anyhow!(why))?;
                            ensure!(view.grid.len() == 128 * 128);
                        }
                        Response::Home { .. } | Response::Room { .. } => view_cache.clear(),
                        _ => (),
                    }
                    Ok(response)
                });
                if send.send(evt).is_err() {
                    break;
                }
            }
        });
        let client = Self {
            id,
            process,
            messages,
            directory: home,
        };
        client
            .wait(|m| match m {
                Response::Home {
                    available, version, ..
                } => Some((*available, version.clone())),
                _ => None,
            })
            .and_then(|(approved, version)| {
                ensure!(approved && version == VERSION, "Missing network approval");
                Ok(())
            })?;
        Ok(client)
    }

    fn send(&mut self, r: Request) -> Result<()> {
        let stdin = self.process.stdin.as_mut().context("Engine offline")?;
        serde_json::to_writer(&mut *stdin, &r)?;
        stdin.write_all(b"\n")?;
        stdin.flush()?;
        Ok(())
    }

    fn wait<T>(&self, f: impl Fn(&Response) -> Option<T>) -> Result<T> {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let time = deadline.saturating_duration_since(Instant::now());
            ensure!(!time.is_zero(), "Side {} timed out", self.id);
            let evt = self
                .messages
                .recv_timeout(time)
                .with_context(|| format!("Side {} waiting for response", self.id))??;
            if let Response::Alert { code, .. } = &evt {
                bail!("Side {} alert {code}", self.id);
            }
            if let Some(value) = f(&evt) {
                return Ok(value);
            }
        }
    }

    fn room(&self, predicate: impl Fn(&Room) -> bool) -> Result<Room> {
        self.wait(|m| match m {
            Response::Room { room } if predicate(room) => Some(room.clone()),
            _ => None,
        })
    }

    fn frame(&self, predicate: impl Fn(&View) -> bool) -> Result<Box<View>> {
        self.wait(|m| match m {
            Response::Frame { view } if predicate(view) => Some(view.clone()),
            _ => None,
        })
    }

    fn input(&mut self, number: u64, order: Order) -> Result<()> {
        self.send(Request::Input {
            number,
            order: Box::new(order),
        })
    }

    fn receipt(&self, id: u64, expected: &str) -> Result<()> {
        let response = self.wait(|m| match m {
            Response::Receipt { number, code } if *number == id => Some(code.clone()),
            _ => None,
        })?;
        ensure!(response == expected, "Order {id} returned {response}");
        Ok(())
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.send(Request::Quit);
        for _ in 0..80 {
            if let Ok(Some(_)) = self.process.try_wait() {
                return;
            }
            thread::sleep(Duration::from_millis(25));
        }
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn start_room(path: &Path, count: usize, seed: &str) -> Result<Vec<Client>> {
    start_routed(path, count, seed, Ok)
}

#[path = "room/commanders.rs"]
mod commanders;
#[path = "room/delayed.rs"]
mod delayed;
#[path = "room/tempo.rs"]
mod tempo;

fn start_routed(
    path: &Path,
    count: usize,
    seed: &str,
    mut connect: impl FnMut(std::net::SocketAddr) -> Result<std::net::SocketAddr>,
) -> Result<Vec<Client>> {
    let mut peers = (0..count)
        .map(|id| Client::new(path, id))
        .collect::<Result<Vec<_>>>()?;
    let address = TcpListener::bind("127.0.0.1:0")?.local_addr()?;
    peers[0].send(Request::Host {
        name: "Север".into(),
        seed: seed.into(),
        capacity: count,
        port: address.port(),
    })?;
    peers[0].room(|_| true)?;
    for side in 1..count {
        peers[side].send(Request::Join {
            name: format!("Сторона {}", side + 1),
            address: connect(address)?,
        })?;
        peers[0].room(|r| r.members.len() == side + 1)?;
    }
    for p in &peers[1..] {
        let r = p.room(|r| r.members.len() == count && r.checked)?;
        ensure!(r.local == p.id && r.seed == seed);
    }
    for p in &mut peers {
        p.send(Request::Ready { yes: true })?;
    }
    let lobby = peers[0].room(|r| r.can_start)?;
    ensure!(lobby.members.iter().all(|row| row.ready));
    peers[0].send(Request::Start)?;
    Ok(peers)
}

fn play(path: &Path, count: usize) -> Result<()> {
    let mut peers = start_room(path, count, SEED)?;
    let mut units = Vec::new();
    for p in &mut peers {
        let v = p.frame(|_| true)?;
        ensure!(v.participants == count && v.side == p.id && v.seed == SEED);
        ensure!(v.contacts.is_empty() && v.units.len() == 2);
        ensure!(v.units.iter().all(|u| u.body.side == p.id));
        units.push(v.units[0].body.id);
        let u = &v.units[1].body;
        let mut destination = u.at;
        destination.x += 4500;
        p.input(11, Order::new(Op::Scan).one(u.id))?;
        p.input(12, Order::new(Op::Move).one(u.id).at(destination))?;
    }
    for p in &peers {
        p.receipt(11, "OK")?;
        p.receipt(12, "OK")?;
        p.frame(|v| v.tick >= 84 && v.units[1].scan_at > 0 && v.units[1].body.travel > 0)?;
    }
    peers[0].input(13, Order::new(Op::Hold).one(units[1]))?;
    peers[0].receipt(13, "OWNERSHIP")?;
    let mut tick = 0;
    for p in &peers {
        tick = tick.max(p.frame(|v| v.tick >= 168)?.tick);
    }
    for i in 0..count - 1 {
        peers[i].send(Request::Leave)?;
        if i + 2 < count {
            let threshold = tick + 90;
            for p in &peers[i + 1..] {
                let view = p.frame(|v| v.tick >= threshold && v.defeated.contains(&i))?;
                tick = tick.max(view.tick);
            }
        } else {
            let last = &mut peers[count - 1];
            let finish = last
                .frame(|v| v.tick >= tick && v.finished.is_some())?
                .finished
                .unwrap();
            ensure!(finish.winner == Some(count - 1) && !finish.incomplete);
            last.send(Request::Leave)?;
            eprintln!(
                "{count} peers, accepted concurrent inputs, rejected foreign order, continued after exits, winner {} at {}",
                count - 1,
                finish.tick
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "Requires freshly unpacked approved platform binaries"]
fn approved_rooms() -> Result<()> {
    let path = std::env::var_os("W22_RELEASE_CORE").context("W22_RELEASE_CORE")?;
    let path = std::fs::canonicalize(path)?;
    for count in 2..=4 {
        play(&path, count).with_context(|| format!("Room for {count}"))?;
    }
    Ok(())
}

// Longer acceptance run. Keep each peer in its own OS process and drive it
// entirely through the view delivered to a player. No in-process world or
// debug controls exist in this test. A room runs at normal wall clock speed.
#[test]
#[ignore = "Plays a full real-time game with the official network binaries"]
fn signed_match() -> Result<()> {
    let path = std::env::var_os("W22_RELEASE_CORE").context("W22_RELEASE_CORE")?;
    let path = std::fs::canonicalize(path)?;
    let count = std::env::var("W22_ROOM_SIZE")
        .unwrap_or_else(|_| "2".into())
        .parse::<usize>()?;
    let seed = std::env::var("W22_ROOM_SEED").unwrap_or_else(|_| "482731".into());
    ensure!((2..=4).contains(&count));
    let mut peers = start_room(&path, count, &seed)?;
    let start = Instant::now();
    // Each real desktop consumes frames on its own schedule. Waiting for
    // side N before reading side N+1 here would eventually fill unrelated
    // stdout pipes when a defeated observer needs to recover missed input.
    let outcomes = thread::scope(|scope| {
        let mut tasks = Vec::new();
        for (i, p) in peers.iter_mut().enumerate() {
            let seed = &seed;
            tasks.push(scope.spawn(move || -> Result<_> {
                let mut pilot=w22_orders::pilot::Pilot::default();
                let mut next=0;
                let mut issued=0u64;
                let mut accepted=0u64;
                let mut rejected=std::collections::BTreeMap::new();
                let mut mark=0;
                let mut last_tick=0;
                loop {
                    let deadline=Instant::now()+Duration::from_secs(85);
                    let v=loop {
                        let time=deadline.saturating_duration_since(Instant::now());
                        ensure!(!time.is_zero(),"No new frame from peer {i} after {last_tick}");
                        match p.messages.recv_timeout(time)
                            .with_context(||format!("Peer {i} after {last_tick}"))?? {
                            Response::Frame {view} => break view,
                            Response::Receipt{number,code}=>{
                                ensure!(number>0&&number<=issued);
                                if code=="OK"{accepted+=1}else{*rejected.entry(code).or_insert(0_u64)+=1;}
                            }
                            Response::Alert{code,..}=>bail!("Peer {i} alert {code} at {last_tick}"),
                            Response::State{paused,waiting,..}=>eprintln!("Peer {i} at {last_tick}: paused={paused} waiting={waiting:?}"),
                            _=>{}
                        }
                    };
                    ensure!(&v.seed==seed && v.side==i && v.participants==count);
                    ensure!(v.units.iter().all(|u|u.body.side==i));
                    ensure!(v.tick>=last_tick);
                    last_tick=v.tick;
                    if let Some(result)=v.finished {
                        ensure!(!result.incomplete&&result.tick==v.tick);
                        eprintln!("Peer {i} finished {result:?}");
                        return Ok((result,accepted,issued,rejected))
                    }
                    ensure!(v.tick<=60*90*60&&start.elapsed()<Duration::from_secs(7200),"Match did not finish in time");
                    if v.tick>=mark {
                        mark=v.tick+60*60;
                        eprintln!("peer={i} t={} wall={:.1} issued={issued} accepted={accepted} rejections={rejected:?} hp={} defeated={:?}",
                            v.tick,start.elapsed().as_secs_f32(),v.center.hp,v.defeated);
                    }
                    if v.eliminated||v.tick<next {continue}
                    next=v.tick+60;
                    for order in pilot.think(&v){
                        if order.op==Op::Attack{ensure!(v.contact(order.target).is_some_and(|c|c.visible))}
                        issued+=1;
                        p.input(issued,order)?;
                    }
                }
            }));
        }
        tasks
            .into_iter()
            .map(|t| t.join().expect("TCP driver"))
            .collect::<Result<Vec<_>>>()
    })?;
    let final_result = &outcomes[0].0;
    ensure!(
        outcomes.iter().all(|r| &r.0 == final_result),
        "Different game results"
    );
    ensure!(final_result.winner.is_some() && final_result.stats.iter().any(|s| s.damage >= 1920));
    ensure!(outcomes.iter().all(|r| r.1 > 5));
    let orders: Vec<_> = outcomes
        .iter()
        .map(|(_, accepted, issued, rejected)| (*accepted, *issued, rejected))
        .collect();
    eprintln!(
        "All {count} results identical. Seed {seed}, wall {:.2}s, accepted/issued/rejected={orders:?}",
        start.elapsed().as_secs_f32()
    );
    for (i, p) in peers.iter_mut().enumerate() {
        p.send(Request::Leave)?;
        p.wait(|m| matches!(m, Response::Home { .. }).then_some(()))?;
        p.send(Request::Library)?;
        let saved = p.wait(|m| match m {
            Response::Library { items } => Some(items.clone()),
            _ => None,
        })?;
        ensure!(saved.iter().any(|r| r.seed == seed
            && r.side == i
            && r.complete
            && r.ticks == final_result.tick
            && r.winner == final_result.winner));
    }
    Ok(())
}

// Surrender through a normal order so all four players remain connected.
// A second round needs a new, unanimous ready vote. A survivor is not
// allowed to carry the old stock, orders or control over another side.
#[test]
#[ignore = "Requires an approved public network core"]
fn approved_rooms_rematch() -> Result<()> {
    let path = std::env::var_os("W22_RELEASE_CORE").context("W22_RELEASE_CORE")?;
    let path = std::fs::canonicalize(path)?;
    let mut peers = start_room(&path, 4, SEED)?;
    let mut bases = vec![];
    for p in &peers {
        let v = p.frame(|v| v.tick > 0)?;
        bases.push((
            v.center,
            v.shop,
            v.units.iter().map(|u| u.body.id).collect::<Vec<_>>(),
        ));
    }
    for p in &mut peers[..3] {
        p.input(1, Order::new(Op::Resign))?;
    }
    let mut first = None;
    for p in &peers {
        let result = p.frame(|v| v.finished.is_some())?.finished.unwrap();
        ensure!(!result.incomplete && result.winner == Some(3));
        ensure!(*first.get_or_insert_with(|| result.clone()) == result);
    }
    for p in &mut peers {
        p.send(Request::Again)?;
    }
    for p in &peers {
        let r =
            p.room(|r| r.checked && r.members.len() == 4 && r.members.iter().all(|member| !member.ready))?;
        ensure!(!r.can_start && r.local == p.id && r.seed == SEED);
    }
    for p in &mut peers {
        p.send(Request::Ready { yes: true })?;
    }
    peers[0].room(|r| r.can_start)?;
    peers[0].send(Request::Start)?;
    for (p, (center, shop, units)) in peers.iter_mut().zip(bases) {
        let v = p.frame(|v| v.tick > 0 && v.finished.is_none())?;
        ensure!(v.seed == SEED && v.side == p.id);
        ensure!(v.defeated.is_empty() && !v.eliminated && v.center == center && v.shop == shop);
        ensure!(v.units.iter().map(|u| u.body.id).collect::<Vec<_>>() == units);
        ensure!(v.warehouse.is_empty() && v.jobs().next().is_none());
        p.input(2, Order::new(Op::Scan).one(units[1]))?;
    }
    for p in &peers {
        p.receipt(2, "OK")?;
        p.frame(|v| v.units[1].scan_at > 0)?;
    }
    eprintln!("4 peers started again with the same seed and fresh votes");
    Ok(())
}

// Simulate an unannounced loss. Only child processes from this disposable
// room are closed. No resignation request or synthetic clock is used.
fn lose_connections(path: &Path, lost: usize) -> Result<()> {
    let mut peers = start_room(path, 4, SEED)?;
    let mut ticks = [0; 4];
    for p in &peers {
        ticks[p.id] = p.frame(|v| v.tick >= 90)?.tick;
    }
    let started = Instant::now();
    for p in &mut peers[..lost] {
        p.process.kill()?;
        p.process.wait()?;
    }
    let remaining = &mut peers[lost..];
    let mut suspended = [false; 4];
    let mut resumed = [false; 4];
    let majority = lost == 1;
    let mut session = None;
    let limit = Duration::from_secs(if majority { 90 } else { 68 });
    while started.elapsed() < limit && !resumed[lost..].iter().all(|&b| b) {
        for p in remaining.iter() {
            let i = p.id;
            let response = match p.messages.recv_timeout(Duration::from_millis(100)) {
                Ok(v) => v?,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => bail!("Lost surviving peer {i}"),
            };
            match response {
                Response::Alert { code, .. } => bail!("Surviving peer {i} reported {code}"),
                Response::State {
                    paused: true,
                    waiting,
                    ..
                } if !waiting.is_empty() => {
                    suspended[i] = true;
                }
                Response::Frame { view } => {
                    ensure!(view.finished.is_none(), "Unconfirmed victory for peer {i}");
                    ensure!(view.tick >= ticks[i], "Peer {i} went backwards");
                    if suspended[i] && view.tick > ticks[i] {
                        ensure!(
                            majority && started.elapsed() >= Duration::from_secs(59),
                            "Peer {i} ran without agreement"
                        );
                        ensure!(view.defeated == [0] && !view.eliminated);
                        resumed[i] = true;
                    }
                    ticks[i] = view.tick;
                }
                Response::Home { .. } => bail!("Peer {i} abandoned the match"),
                Response::Room { room } => {
                    // The running match also emits Room to refresh reachability
                    // and latency, including when a peer disappears.
                    ensure!(room.local == i && room.seed == SEED && room.members.len() == 4);
                    ensure!(!room.code.is_empty() && room.checked && !room.can_start);
                    ensure!(session.get_or_insert_with(|| room.code.clone()) == &room.code);
                }
                _ => {}
            }
        }
    }
    ensure!(suspended[lost..].iter().all(|&b| b), "Missing pause");
    for p in remaining.iter_mut() {
        ensure!(p.process.try_wait()?.is_none());
    }
    if !majority {
        eprintln!(
            "Two survivors still waiting after {:.1}s, no result or new ticks",
            started.elapsed().as_secs_f32()
        );
        return Ok(());
    }
    ensure!(resumed[lost..].iter().all(|&b| b), "Majority did not resume");
    for p in remaining.iter_mut() {
        let v = p.frame(|v| v.tick > ticks[p.id])?;
        ensure!(v.seed == SEED && v.defeated == [0]);
        p.input(41, Order::new(Op::Scan).one(v.units[1].body.id))?;
    }
    for p in remaining.iter() {
        p.receipt(41, "OK")?;
        p.frame(|v| v.units[1].scan_at > 0)?;
    }
    for p in &mut remaining[..2] {
        p.input(42, Order::new(Op::Resign))?;
    }
    let mut common = None;
    for p in remaining.iter() {
        let result = p.frame(|v| v.finished.is_some())?.finished.unwrap();
        ensure!(!result.incomplete && result.winner == Some(3));
        ensure!(*common.get_or_insert_with(|| result.clone()) == result);
    }
    eprintln!("Three survivors resumed after loss, accepted orders, and agreed on a winner");
    Ok(())
}

#[test]
#[ignore = "Requires four approved processes and two real timeout periods"]
fn approved_rooms_connection_loss() -> Result<()> {
    let path = std::env::var_os("W22_RELEASE_CORE").context("W22_RELEASE_CORE")?;
    let path = std::fs::canonicalize(path)?;
    for lost in [1, 2] {
        lose_connections(&path, lost).with_context(|| format!("{lost} connections lost"))?;
    }
    Ok(())
}
