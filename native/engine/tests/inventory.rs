use std::collections::BTreeSet;
use w22_core::{
    deposits::Pile,
    protocol::{
        catalog::{
            Item, PARTS,
            Part::{self, *},
        },
        math::*,
        orders::Op,
        state::*,
        terrain::*,
    },
    world::World,
};

#[test]
fn sealed_shafts_are_cover_for_every_deployment_and_never_part_of_a_pile() {
    for count in 2..=4 {
        for first in 0..4 {
            for second in 0..4 {
                if first == second {
                    continue;
                }
                let mut deployment = Deployment::default();
                deployment.corners.swap(0, first);
                let slot = deployment.corners.iter().position(|&x| x == second).unwrap();
                deployment.corners.swap(1, slot);
                let w = World::deployed(42, count, deployment).unwrap();
                for b in &w.field.map.shafts {
                    assert!(w.field.blocks.contains(b) && w.field.cover.contains(b));
                    assert!(w.piles.iter().all(|p| !b.contains(p.at, 3_000)));
                    let a = b.at.offset(-b.w - 6_000, 0);
                    let z = b.at.offset(b.w + 6_000, 0);
                    assert!(!w22_core::space::clear(a, z, 1_000, &w.field.blocks));
                    let route = w22_core::space::route(a, z, &w.field.blocks, 1_000);
                    assert_eq!(route.last(), Some(&z));
                    assert!(route.len() > 1);
                }
            }
        }
    }
}

#[test]
fn field_layout_and_published_inventory() {
    for count in 2..=4 {
        let w = World::new(0x1234_5678_89ab_cdef, count).unwrap();
        assert_eq!(w.piles.len(), 77 * count + 1);
        assert_eq!(w.field.map.rocks.len(), 6 * count);
        let mut serials = BTreeSet::new();
        let mut positions = BTreeSet::new();
        for p in &w.piles {
            assert!(positions.insert((p.at.x, p.at.y)));
            assert_eq!(w.field.map.ground(p.at), p.ground, "{} {:?}", p.label, p.at);
            for k in p.items() {
                assert!(serials.insert(k.id), "{}", k.id);
                assert!(k.condition <= 66 || (84..=100).contains(&k.condition));
                if k.kind.battery() && k.condition >= 75 {
                    assert_eq!((k.charge, k.condition), (10000, 100))
                }
            }
        }
        let base = Home::new(0);
        let local: Vec<_> = w.piles.iter().filter(|p| p.zone == Zone::Local).collect();
        assert_eq!(local.len(), 75 * count);
        let totals = [
            101, 291, 69, 13, 217, 591, 96, 486, 315, 483, 182, 230, 192, 184, 67, 69, 24, 25, 162, 308, 29,
            62, 8, 19, 153, 3, 2, 177, 59, 32, 64, 62, 47, 15, 45, 1, 1, 1, 1, 5, 8, 8,
        ];
        for (i, p) in local.chunks_exact(75).enumerate() {
            let home = Home::new(i);
            let pad = Workshop::new(i, 5);
            let mut good = [0; 42];
            for (j, pile) in p.iter().enumerate() {
                assert!(!pad.apron().contains(pile.at, 1000) && !pad.hall.contains(pile.at, 1000));
                assert_eq!(pile.at.x * home.sx, local[j].at.x * base.sx);
                assert_eq!(pile.at.y * home.sy, local[j].at.y * base.sy);
                assert_eq!(pile.items().len(), local[j].items().len());
                for (a, b) in pile.items().iter().zip(local[j].items()) {
                    assert_eq!(*a, Item { id: a.id, ..*b });
                    if a.condition >= 75 {
                        good[a.kind as usize] += 1
                    }
                }
            }
            assert_eq!(p.iter().filter(|l| l.dual()).count(), 50);
            for k in PARTS {
                assert!(good[k as usize] >= totals[k as usize], "{k:?}")
            }
            assert_eq!(totals.iter().sum::<i32>(), 4907);
            assert!((4907..=4933).contains(&good.iter().sum::<i32>()));
        }
        assert_eq!(w.piles.iter().filter(|p| p.zone == Zone::Center).count(), 1);
        for zone in [Zone::Heavy, Zone::Artillery] {
            let fronts = w.piles.iter().filter(|p| p.zone == zone).collect::<Vec<_>>();
            assert_eq!(fronts.len(), count);
            for p in fronts {
                let keys: &[Part] = if zone == Zone::Heavy {
                    &[GunHeavy, AmmoHeavy, AmmoHeavy, AmmoHeavy, Plate]
                } else {
                    &[Art, AmmoArt, AmmoArt, Plate]
                };
                for (j, key) in keys.iter().enumerate() {
                    let a = p.items()[j];
                    let b = p.items()[p.items().len() - j - 1];
                    assert_eq!(a.kind, *key);
                    assert_eq!(a, Item { id: a.id, ..b });
                    if a.kind == AmmoHeavy {
                        assert_eq!(a.rounds, AmmoHeavy.capacity())
                    }
                }
            }
        }
    }
}

fn joint_work(same: bool) -> World {
    let mut w = World::new(41, 2).unwrap();
    let items = vec![Item::new(Cell, 91), Item::new(Cpu, 92)];
    w.piles = vec![Pile::new(
        2000,
        pt(0, 0),
        "Тест",
        Zone::Local,
        pt(1, 0),
        3800,
        items,
    )];
    w.units.retain(|u| !u.body.air);
    for (i, u) in w.units.iter_mut().enumerate() {
        u.body.at = if i == 0 {
            pt(4000, 0)
        } else if same {
            pt(3800, 3000)
        } else {
            pt(-4000, 0)
        };
        u.program = Some(Program {
            target: 2000,
            ..Program::new(Op::Collect, Stage::Load)
        });
        w.players[i]
            .assign(u, Task::new(TaskKind::Load).at(2000).recurring())
            .unwrap();
    }
    w
}

#[test]
fn workers_can_share_a_stack_but_never_a_serial() {
    for same in [false, true] {
        let mut w = joint_work(same);
        let checkpoint = w.clone();
        let before = checkpoint.digest();
        let p = &w.piles[0];
        assert!(!p.approachable(pt(0, 3000)));
        assert!(p.approachable(pt(3000, 0)));
        assert_eq!(p.ticks(Cell, 0, 200), 24);
        assert_eq!(p.ticks(Cell, 4, 200), 55);
        for _ in 0..23 {
            w.step()
        }
        assert_eq!(w.piles[0].items().len(), 2);
        w.step();
        assert_eq!(w.piles[0].items().len(), usize::from(same));
        let parts = w
            .units
            .iter()
            .flat_map(|u| u.cargo.iter().map(|k| k.id))
            .collect::<BTreeSet<_>>();
        assert_eq!(parts.len(), if same { 1 } else { 2 });
        assert_eq!(checkpoint.digest(), before);
        assert_eq!(checkpoint.piles[0].items().len(), 2);
        let mut altered = checkpoint.clone();
        altered.piles[0].take(91).unwrap();
        assert_ne!(before, altered.digest());
    }
}
