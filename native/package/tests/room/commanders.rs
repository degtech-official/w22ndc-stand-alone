//! Real, separate clients. No room credential enters an order or replay.
use super::*;

fn party() -> Result<Vec<Client>> {
    let path = std::env::var_os("W22_RELEASE_CORE").context("W22_RELEASE_CORE")?;
    let path = std::fs::canonicalize(path)?;
    let address = TcpListener::bind("127.0.0.1:0")?.local_addr()?;
    let mut group = (0..4)
        .map(|id| Client::new(&path, id))
        .collect::<Result<Vec<_>>>()?;
    group[0].send(Request::Host {
        name: "Полюс".into(),
        seed: SEED.into(),
        capacity: 2,
        port: address.port(),
    })?;
    let codes = group[0].room(|r| r.invitations.is_some())?.invitations.unwrap();
    group[1].send(Request::JoinTeam {
        name: "Альтаир".into(),
        address,
        invitation: codes.command.clone(),
    })?;
    let ally = group[1].room(|r| r.invitations.is_some())?;
    ensure!(
        ally.seat == 1 && ally.local == 0 && !ally.observer() && ally.invitations.as_ref() == Some(&codes)
    );
    group[2].send(Request::JoinTeam {
        name: "Смотритель".into(),
        address,
        invitation: codes.watch.clone(),
    })?;
    let observer = group[2].room(|r| r.members.len() == 3)?;
    ensure!(observer.observer() && observer.local == 0 && observer.invitations.is_none());
    group[3].send(Request::Join {
        name: "Вега".into(),
        address,
    })?;
    for p in &mut group {
        let r = p.room(|r| r.checked && r.members.len() == 4 && (p.id == 2 || r.invitations.is_some()))?;
        ensure!(r.sides() == 2 && r.seat == p.id);
        ensure!(r.names() == ["Полюс", "Вега"]);
        if p.id == 3 {
            ensure!(r.local == 1 && r.invitations.as_ref() != Some(&codes));
        }
        if p.id != 2 {
            p.send(Request::Ready { yes: true })?;
        }
    }
    group[0].room(|r| r.can_start)?;
    group[0].send(Request::Start)?;
    for p in &group {
        let v = p.frame(|v| v.tick > 0)?;
        let crew = v.crew.context("crew")?;
        ensure!(v.participants == 2 && v.side == usize::from(p.id == 3));
        ensure!(crew.observer == (p.id == 2) && crew.seat == p.id);
        ensure!(crew.commanders.len() == if p.id == 3 { 1 } else { 2 });
    }
    Ok(group)
}

#[test]
#[ignore = "Requires unpacked approved platform binaries"]
fn approved_rooms_allies_and_observer() -> Result<()> {
    let mut clients = party()?;
    let start = clients[1].frame(|_| true)?;
    let id = start.units[1].body.id;
    let collector = start.units[0].body.id;
    for (author, enabled) in [(1, false), (0, true)] {
        clients[author].send(Request::Collection {
            ids: vec![collector],
            enabled,
        })?;
        let mut tick = 0;
        for p in &clients[..3] {
            let switch = p.wait(|m| match m {
                Response::Collection { settings } => Some(settings.clone()),
                _ => None,
            })?;
            ensure!(switch == [(collector, enabled)]);
            tick = tick.max(p.frame(|_| true)?.tick);
        }
        let private = clients[3].wait(|m| match m {
            Response::Collection { .. } => Some(false),
            Response::Frame { view } if view.tick >= tick => Some(true),
            _ => None,
        })?;
        ensure!(private, "other team received a collection switch");
    }
    clients[2].input(1, Order::new(Op::Scan).one(id))?;
    clients[2].receipt(1, "OBSERVER")?;
    clients[1].input(2, Order::new(Op::Scan).one(id))?;
    clients[1].receipt(2, "OK")?;
    let scan = clients[0].frame(|v| {
        v.crew
            .as_ref()
            .and_then(|c| c.last(id))
            .is_some_and(|a| a.seat == 1 && a.op == Op::Scan)
    })?;
    ensure!(
        clients[3]
            .frame(|v| v.tick >= scan.tick)?
            .crew
            .unwrap()
            .orders
            .is_empty()
    );
    clients[0].input(3, Order::new(Op::Resign))?;
    clients[0].receipt(3, "OK")?;
    let asked = clients[1].frame(|v| v.crew.as_ref().is_some_and(|c| c.votes() == 1))?;
    ensure!(!asked.eliminated && !asked.crew.unwrap().voted());
    clients[0].input(4, Order::new(Op::Resign).toggle(false))?;
    clients[0].receipt(4, "OK")?;
    clients[1].frame(|v| v.crew.as_ref().is_some_and(|c| c.votes() == 0))?;
    let begin = Instant::now();
    clients[0].send(Request::Leave)?;
    let next = clients[1].frame(|v| v.crew.as_ref().is_some_and(|c| c.commanders.len() == 1))?;
    ensure!(!next.eliminated && next.finished.is_none());
    clients[1].input(5, Order::new(Op::Hold).one(id))?;
    clients[1].receipt(5, "OK")?;
    clients[1].send(Request::Leave)?;
    for p in &clients[2..] {
        let result = p.frame(|v| v.finished.is_some())?.finished.unwrap();
        ensure!(result.winner == Some(1) && !result.incomplete);
    }
    ensure!(begin.elapsed() < Duration::from_secs(30));
    eprintln!(
        "Two commanders, one observer and one opponent confirmed both exits after {:.2}s",
        begin.elapsed().as_secs_f32()
    );
    Ok(())
}

// A new core process per participant, in its own original profile. No
// credentials or snapshots are copied by this test, even between allies.
#[test]
#[ignore = "Requires four extracted official cores over TCP"]
fn approved_rooms_restore_the_same_seats_after_a_restart() -> Result<()> {
    let path = std::env::var_os("W22_RELEASE_CORE").context("W22_RELEASE_CORE")?;
    let path = std::fs::canonicalize(path)?;
    let mut group = party()?;
    let title = "Общий рубеж";
    group[1].send(Request::SaveGame { title: title.into() })?;
    let mut key = String::new();
    let mut tick = 0;
    for p in &mut group {
        let prompt = p.wait(|r| match r {
            Response::SavePrompt { pending: Some(v) } => Some(v.clone()),
            _ => None,
        })?;
        ensure!(prompt.proposer == "Альтаир" && prompt.title == title && prompt.total == 4);
        ensure!(prompt.voted == (p.id == 1));
        if key.is_empty() {
            key = prompt.id.clone();
            tick = prompt.tick;
        }
        ensure!(tick == prompt.tick && key == prompt.id);
        if !prompt.voted {
            p.send(Request::SaveVote {
                id: prompt.id,
                yes: true,
            })?;
        }
    }
    for p in &group {
        let save = p.wait(|r| match r {
            Response::Stored { info } => Some(info.clone()),
            _ => None,
        })?;
        ensure!(save.tick == tick && save.key == key && save.participants == 4 && save.online);
        ensure!(save.observer == (p.id == 2) && save.side == usize::from(p.id == 3));
    }
    let homes = group.iter().map(|p| p.directory.clone()).collect::<Vec<_>>();
    drop(group);
    let mut group = homes
        .into_iter()
        .enumerate()
        .map(|(i, home)| Client::open(&path, i, home))
        .collect::<Result<Vec<_>>>()?;
    let address = TcpListener::bind("127.0.0.1:0")?.local_addr()?;
    for (n, i) in [3usize, 2, 1, 0].into_iter().enumerate() {
        let p = &mut group[i];
        p.send(Request::Saves)?;
        let saves = p.wait(|r| match r {
            Response::Saves { items, skipped: 0 } => Some(items.clone()),
            _ => None,
        })?;
        ensure!(saves.len() == 1 && saves[0].key == key && saves[0].title == title);
        p.send(Request::Restore {
            key: saves[0].key.clone(),
            port: (n == 0).then_some(address.port()),
            address: (n > 0).then_some(address),
        })?;
        let r = p.room(|r| r.members.len() == n + 1 && r.checked)?;
        ensure!(r.local == usize::from(i == 3) && r.observer() == (i == 2) && r.seat == n);
        ensure!(r.names() == ["Полюс", "Вега"] && r.invitations.is_none());
        let info = r.continuation.context("saved roster")?;
        ensure!(info.tick == tick && info.required == 4 && info.missing.len() == 3 - n);
    }
    for (i, p) in group.iter_mut().enumerate() {
        if i != 0 {
            p.room(|r| r.members.len() == 4 && r.checked)?;
        }
        if i != 2 {
            p.send(Request::Ready { yes: true })?;
        }
    }
    let lobby = group[3].room(|r| r.members.iter().filter(|p| p.ready).count() == 3)?;
    ensure!(!lobby.can_start);
    group[2].send(Request::Ready { yes: true })?;
    group[3].room(|r| r.can_start)?;
    group[3].send(Request::Start)?;
    for p in &group {
        let v = p.frame(|v| v.tick >= tick + 60)?;
        ensure!(v.seed == SEED && v.side == usize::from(p.id == 3) && v.finished.is_none());
        let crew = v.crew.context("crew after restore")?;
        ensure!(crew.observer == (p.id == 2) && crew.commanders.len() == if p.id == 3 { 1 } else { 2 });
    }
    eprintln!("Restored four different profiles at {tick} with the other team opening the room");
    Ok(())
}

#[test]
#[ignore = "Waits for an actual 60 second disconnection"]
fn approved_rooms_one_missing_commander() -> Result<()> {
    let mut clients = party()?;
    clients[1].input(9, Order::new(Op::Resign))?;
    clients[1].receipt(9, "OK")?;
    clients[0].frame(|v| v.crew.as_ref().is_some_and(|c| c.votes() == 1))?;
    let start = Instant::now();
    clients[0].process.kill()?;
    clients[0].process.wait()?;
    let mut seen = false;
    let mut tick = None;
    let mut returned = [false; 4];
    while start.elapsed() < Duration::from_secs(90) && !returned[1..].iter().all(|&ok| ok) {
        for p in &clients[1..] {
            match p.messages.recv_timeout(Duration::from_millis(100)) {
                Ok(Ok(Response::Frame { view })) => {
                    ensure!(!view.eliminated && view.finished.is_none());
                    let crew = view.crew.context("crew")?;
                    if p.id == 1 && crew.commanders.iter().any(|a| a.reconnect_seconds.is_some()) {
                        seen = true;
                        ensure!(*tick.get_or_insert(view.tick) == view.tick);
                    }
                    if seen
                        && tick.is_some_and(|t| view.tick > t)
                        && start.elapsed() >= Duration::from_secs(59)
                    {
                        ensure!(crew.commanders.len() == 1 && crew.votes() == 0 && view.defeated.is_empty());
                        returned[p.id] = true;
                    }
                }
                Ok(Ok(Response::Alert { code, .. })) => bail!("Unexpected {code}"),
                Ok(Err(err)) => return Err(err),
                Err(mpsc::RecvTimeoutError::Disconnected) => bail!("Connection lost"),
                _ => (),
            }
        }
    }
    ensure!(seen && returned[1..].iter().all(|&ok| ok));
    eprintln!(
        "Ally kept command and cleared the old ballot after {:.2}s",
        start.elapsed().as_secs_f32()
    );
    Ok(())
}

#[test]
#[ignore = "Requires twelve separate approved game processes"]
fn approved_rooms_four_sides_with_commanders_and_observers() -> Result<()> {
    let path = std::env::var_os("W22_RELEASE_CORE").context("W22_RELEASE_CORE")?;
    let path = std::fs::canonicalize(path)?;
    let address = TcpListener::bind("127.0.0.1:0")?.local_addr()?;
    let mut peers = (0..12)
        .map(|id| Client::new(&path, id))
        .collect::<Result<Vec<_>>>()?;
    let mut keys = Vec::new();
    for i in 0..peers.len() {
        let name = format!("Пилот {}", i + 1);
        let entry = if i == 0 {
            Request::Host {
                name,
                seed: SEED.into(),
                capacity: 4,
                port: address.port(),
            }
        } else if i < 4 {
            Request::Join { name, address }
        } else {
            let code: &w22_protocol::wire::Invitations = &keys[i % 4];
            Request::JoinTeam {
                name,
                address,
                invitation: if i < 8 {
                    code.command.clone()
                } else {
                    code.watch.clone()
                },
            }
        };
        peers[i].send(entry)?;
        let room = peers[i].room(|r| r.members.len() == i + 1 && (i >= 8 || r.invitations.is_some()))?;
        ensure!(room.seat == i && room.local == i % 4 && room.observer() == (i >= 8));
        if i < 4 {
            let code = room.invitations.context("Invitation")?;
            ensure!(!keys.contains(&code));
            keys.push(code);
        } else if i < 8 {
            ensure!(room.invitations.as_ref() == Some(&keys[i % 4]));
        } else {
            ensure!(room.invitations.is_none());
        }
    }
    for p in &mut peers {
        let r = p.room(|r| r.members.len() == 12 && r.checked)?;
        ensure!(r.sides() == 4 && r.members.iter().filter(|m| m.observer).count() == 4);
        if p.id < 8 {
            p.send(Request::Ready { yes: true })?;
        }
    }
    let lobby = peers[0].room(|r| r.can_start)?;
    ensure!(lobby.members.iter().filter(|p| p.ready).count() == 8);
    peers[0].send(Request::Start)?;
    // The commanders on each side act on the same scout at once.
    for p in &mut peers {
        let v = p.frame(|v| v.tick > 0)?;
        let crew = v.crew.context("crew")?;
        ensure!(v.participants == 4 && crew.commanders.len() == 2 && v.side == p.id % 4);
        ensure!(crew.observer == (p.id >= 8) && crew.seat == p.id);
        let scout = v.units[1].body;
        if p.id < 4 {
            p.input(1, Order::new(Op::Scan).one(scout.id))?;
        } else if p.id < 8 {
            let mut to = scout.at;
            to.x += 4500;
            p.input(1, Order::new(Op::Move).one(scout.id).at(to))?;
        }
    }
    for p in &peers {
        if p.id < 8 {
            p.receipt(1, "OK")?;
        }
        let v = p.frame(|v| v.tick >= 84 && v.units[1].scan_at > 0 && v.units[1].body.travel > 0)?;
        let crew = v.crew.context("crew")?;
        ensure!(!crew.orders.is_empty() && crew.orders.iter().all(|o| o.seat % 4 == v.side));
    }
    for p in &mut peers[..3] {
        p.input(2, Order::new(Op::Resign))?;
    }
    for p in &peers[..3] {
        p.receipt(2, "OK")?;
    }
    for p in &peers[4..7] {
        let v = p.frame(|v| v.crew.as_ref().is_some_and(|c| c.votes() == 1))?;
        ensure!(v.finished.is_none() && v.defeated.is_empty() && !v.crew.unwrap().voted());
    }
    for p in &mut peers[4..7] {
        p.input(3, Order::new(Op::Resign))?;
    }
    let mut result = None;
    for p in &peers {
        let end = p.frame(|v| v.finished.is_some())?.finished.unwrap();
        ensure!(end.winner == Some(3) && !end.incomplete && end.stats.len() == 4);
        ensure!(*result.get_or_insert(end.tick) == end.tick);
    }
    eprintln!(
        "Twelve seats confirmed the same result at {:?} with eight commanders and four observers",
        result
    );
    Ok(())
}
