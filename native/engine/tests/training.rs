use w22_core::{
    protocol::{math::*, orders::*},
    world::World,
};
use w22_orders::pilot::Pilot;

#[test]
fn start_geometry_and_color_are_independent() {
    use w22_core::protocol::terrain::Deployment;
    for a in 0..4 {
        for b in 0..4 {
            if a == b {
                continue;
            }
            let mut d = Deployment::default();
            d.choose(0, false, a, 2, true).unwrap();
            d.choose(1, false, b, 2, true).unwrap();
            d.choose(0, true, 3, 2, true).unwrap();
            for count in 2..=4 {
                let w = World::deployed(482731, count, d).unwrap();
                for side in 0..count {
                    let v = w.projection(side, false);
                    assert_eq!(v.deployment, d);
                    assert_eq!(v.center.at, d.home(side).at);
                    assert_eq!(v.shop.sx, v.home.sx);
                    assert_eq!(v.shop.sy, v.home.sy);
                    assert_eq!(v.units.len(), 2);
                    assert!(
                        v.units
                            .iter()
                            .all(|u| u.body.paint == d.colors[side] && u.body.at.dist(v.home.at) < 20000)
                    );
                }
                assert_eq!(w.piles.iter().filter(|s| s.zone.shared()).count(), count * 2);
            }
        }
    }
}

#[test]
fn relay_continues_from_connected_post_and_does_not_remove_its_parent() {
    use w22_orders::relay;
    let w = World::new(482731, 2).unwrap();
    let mut view = w.view(0);
    let goal = Pos::default();
    let mut scout = view.units[1].clone();
    let home = view.home.at;
    scout.body.at = home.towards(goal, 58000);
    scout.relay = view.center.id;
    scout.altitude = 24000;
    scout.linked = true;
    view.units[1] = scout.clone();
    let mut second = scout.clone();
    second.body.id += 1;
    second.body.at = home.towards(goal, 116000);
    second.relay = scout.body.id;
    view.units.push(second.clone());
    let mut third = scout.clone();
    third.body.id += 2;
    third.body.at = home;
    view.units.push(third.clone());
    assert_eq!(relay::origin(&view, &[third.body.id], goal), second.body.at);
    let plan = relay::deploy(&view, &[third.body.id], goal);
    assert_eq!(plan.len(), 1);
    let at = pt(plan[0].x.unwrap(), plan[0].y.unwrap());
    assert!(at.dist(home) > 116000 && at.dist(second.body.at) <= relay::HOP);
    assert_eq!(relay::origin(&view, &[scout.body.id, third.body.id], goal), home);
}

#[test]
fn no_goals_before_three_completed_trips_and_no_orders_for_a_partial_chain() {
    use w22_orders::guidance;
    let w = World::new(482731, 2).unwrap();
    let mut v = w.view(0);
    v.tick = 180 * HZ;
    v.stats.cycles = 2;
    assert!(guidance::opportunities(&v).is_empty());
    v.stats.cycles = 3;
    v.tick -= 1;
    assert!(guidance::opportunities(&v).is_empty());
    v.tick += 1;
    assert!(guidance::opportunities(&v).len() >= 2);
    assert!(guidance::dispatch(&v, Pos::default()).is_empty());
}

#[test]
fn dispatch_accepts_the_factory_exit_but_preserves_user_routes() {
    use w22_core::protocol::state::Task;
    use w22_orders::guidance;
    let mut v = World::new(482731, 2).unwrap().view(0);
    let mut fresh = v.units[1].clone();
    let exit = v.shop.lanes[0].exit.offset(0, -v.shop.sy * 11500);
    fresh.queue = vec![Task::travel(exit)];
    for _ in 0..3 {
        fresh.body.id += 1;
        v.units.push(fresh.clone());
    }
    let goal = Pos::default();
    assert_eq!(guidance::dispatch(&v, goal).len(), 4);
    v.units[2].queue[0].automatic = false;
    assert!(guidance::dispatch(&v, goal).is_empty());
    v.units[2].queue[0].automatic = true;
    v.units[2].queue.push(Task::travel(goal));
    assert!(guidance::dispatch(&v, goal).is_empty());
}

#[test]
fn the_training_pilot_has_to_find_parts_and_can_only_attack_contacts() {
    let mut w = World::new(482731, 2).unwrap();
    let mut bot = Pilot::default();
    let mut fired = false;
    for _ in 0..(36 * 60 * HZ / BATCH) {
        if w.tick % (180 * HZ) == 0 {
            let p = &w.players[1];
            let connections = w.units.iter().filter(|u| u.body.side == 1 && u.linked).count();
            eprintln!(
                "{} s: {} delivered, {} built ({} linked), raw {}/{}, {} jobs, enemy {}",
                w.tick / HZ,
                p.stats.gathered,
                p.stats.built,
                connections,
                p.metal,
                p.electronics,
                p.jobs().count(),
                w.players[0].center.hp
            );
        }
        let actions = if w.tick % HZ == 0 {
            bot.think(&w.projection(1, false))
        } else {
            vec![]
        };
        for a in &actions {
            if a.op == Op::Attack {
                assert!(w.view(1).contact(a.target).unwrap().visible);
            }
        }
        let receipts = w.advance(&[vec![], actions]);
        if receipts[1].iter().any(|r| r == "CONTACT") {
            panic!("bot targeted an unseen object")
        }
        fired |= w.units.iter().any(|u| u.shot > 0);
        if w.finished.is_some() {
            break;
        }
    }
    let p = &w.players[1];
    let last = w
        .view(1)
        .units
        .iter()
        .map(|u| {
            (
                &u.name,
                u.body.at,
                u.trips,
                u.energy,
                u.rounds(),
                u.target,
                u.blocked,
            )
        })
        .map(|d| format!("{d:?}"))
        .collect::<Vec<_>>();
    eprintln!(
        "t={} stats {:?} enemy center {} units {:?}",
        w.tick, p.stats, w.players[0].center.hp, last
    );
    assert!(p.stats.gathered > 0 && p.stats.built > 0 && fired);
    assert_eq!(w.players[0].center.hp, 0);
    assert_eq!(w.finished.unwrap().winner, Some(1));
}
