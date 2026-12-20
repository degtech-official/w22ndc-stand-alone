use w22_core::{
    protocol::{math::*, orders::*},
    world::World,
};
use w22_orders::pilot::Pilot;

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
