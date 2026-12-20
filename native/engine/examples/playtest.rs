//! Repeatable, non-interactive playtest. Uses the standard training pilot,
//! each side's own field of view, and normal player orders only.
//! cargo run --release -p w22-core --example playtest -- 4 482731 2700
use serde_json::json;
use std::{collections::BTreeMap, time::Instant};
use w22_core::{
    protocol::{
        math::{BATCH, HZ},
        orders::Op,
        state::TaskKind,
    },
    world::World,
};
use w22_orders::pilot::Pilot;

#[derive(Default)]
struct Times(Vec<u128>);
impl Times {
    fn record(&mut self, start: Instant) {
        self.0.push(start.elapsed().as_micros())
    }
    fn summary(&mut self) -> serde_json::Value {
        self.0.sort_unstable();
        let n = self.0.len();
        if n == 0 {
            return json!(null);
        }
        let at = |q: usize| self.0[(n - 1) * q / 100];
        json!({"samples":n,"p50":at(50),"p95":at(95),"p99":at(99),"max":at(100)})
    }
}
fn main() {
    let mut args = std::env::args().skip(1);
    let sides: usize = args.next().unwrap().parse().unwrap();
    let seed: u64 = args.next().unwrap().parse().unwrap();
    let seconds: i64 = args.next().unwrap().parse().unwrap();
    let passive = args.next().as_deref() == Some("passive");
    let start = Instant::now();
    let mut world = World::new(seed, sides).unwrap();
    let init = start.elapsed().as_millis();
    let mut bots: Vec<_> = (0..sides).map(|_| Pilot::default()).collect();
    let mut compute = Times::default();
    let mut decisions = Times::default();
    let mut view = Times::default();
    let mut busy = Times::default();
    let mut peak = 0;
    let mut battles = 0;
    let mut concurrent = 0;
    let mut moving = 0;
    let mut positions = Vec::new();
    let mut commands = 0;
    let mut failures = BTreeMap::new();
    let mut first = BTreeMap::new();
    let mut snapshot = 0;
    let mut contact = None;
    let mut next = 60 * HZ;
    while world.finished.is_none() && world.tick < seconds * HZ {
        let mut batch = vec![vec![]; sides];
        let stamp = Instant::now();
        if world.tick % HZ == 0 {
            for (i, pilot) in bots.iter_mut().enumerate() {
                if i == 0 && passive {
                    continue;
                }
                let visible = world.projection(i, false);
                if visible.contacts.iter().any(|c| c.visible) {
                    contact.get_or_insert(world.tick);
                }
                let orders = pilot.think(&visible);
                for o in &orders {
                    // A planned destination is public geometry. A live attack
                    // needs a currently known, visible contact.
                    if o.op == Op::Attack {
                        assert!(visible.contact(o.target).is_some_and(|c| c.visible));
                    }
                }
                commands += orders.len();
                batch[i] = orders;
            }
            decisions.record(stamp);
        }
        let tick = world.tick;
        let stamp = Instant::now();
        // Observe actual trigger ticks separately from simultaneous orders.
        // Each batch uses the same public input / step sequence as advance().
        let receipts = world.input(&batch);
        let mut shots = false;
        let mut shot_in_motion = false;
        for _ in 0..BATCH {
            if world.finished.is_some() {
                break;
            }
            positions.clear();
            positions.extend(
                world
                    .units
                    .iter()
                    .filter(|u| u.body.weapon.is_some())
                    .map(|u| (u.body.id, u.body.at)),
            );
            world.step();
            for u in &world.units {
                if u.body.shot_tick != world.tick {
                    continue;
                }
                shots = true;
                first.entry("shot").or_insert(world.tick);
                if positions
                    .iter()
                    .any(|&(id, at)| id == u.body.id && at != u.body.at)
                {
                    first.entry("fire_while_moving").or_insert(world.tick);
                    shot_in_motion = true;
                }
            }
        }
        moving += usize::from(shot_in_motion);
        compute.record(stamp);
        assert!(world.finished.is_some() || world.tick - tick == BATCH);
        for (orders, states) in batch.iter().zip(receipts) {
            assert_eq!(states.len(), orders.len());
            for (order, code) in orders.iter().zip(states) {
                if code != "OK" {
                    *failures
                        .entry(format!("{:?}:{}", order.op, code))
                        .or_insert(0_u32) += 1;
                }
            }
        }
        peak = peak.max(world.units.len());
        if shots || !world.shots.is_empty() {
            busy.0.push(*compute.0.last().unwrap());
        }
        battles += usize::from(shots);
        let at_once = world.units.iter().any(|u| {
            let running = |kind| u.queue.iter().any(|t| t.kind == kind && t.running);
            running(TaskKind::Move) && running(TaskKind::Fire)
        });
        concurrent += usize::from(at_once);
        let gather = world.players.iter().any(|p| p.stats.gathered > 0);
        let built = world.players.iter().any(|p| p.stats.built > 0);
        let damage = world.players.iter().any(|p| p.stats.damage > 0);
        for (label, ok) in [
            ("delivery", gather),
            ("construction", built),
            ("damage", damage),
            ("concurrent_orders", at_once),
        ] {
            if ok {
                first.entry(label).or_insert(world.tick);
            }
        }
        if world.tick % HZ == 0 {
            let time = Instant::now();
            let state = world.view(0);
            let bytes = serde_json::to_vec(&state).unwrap();
            snapshot = snapshot.max(bytes.len());
            view.record(time);
        }
        if world.tick >= next || world.finished.is_some() {
            eprintln!(
                "{} s, {} units, {} orders, {:?}",
                world.tick / HZ,
                world.units.len(),
                commands,
                world
                    .players
                    .iter()
                    .map(|p| (p.stats.gathered, p.stats.built, p.stats.damage, p.center.hp))
                    .collect::<Vec<_>>()
            );
            next += 60 * HZ;
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    let stats = world.players.iter().map(|p| &p.stats).collect::<Vec<_>>();
    let result = world.finished.as_ref().map(|v| v.winner);
    println!(
        "{}",
        json!({"sides":sides,"seed":seed.to_string(),"passive":passive,
        "elapsed_seconds":elapsed,"init_ms":init,"ticks":world.tick,"winner":result,
        "stats":stats,"peak_units":peak,"orders":commands,"rejections":failures,
        "first_tick":first,"first_contact":contact,"max_full_view_bytes":snapshot,
        "firing_batches":battles,"moving_fire_batches":moving,"concurrent_order_batches":concurrent,"batch_ticks":BATCH,
        "simulation_us":compute.summary(),"combat_us":busy.summary(),
        "all_pilots_us":decisions.summary(),"single_view_full_json_us":view.summary()})
    );
}
