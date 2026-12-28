//! Export public observations for the offline image regression test.
//! cargo run -p w22-core --example optics -- NEW_DIRECTORY
use std::{env, fs, path::Path};
use w22_core::{
    deposits::Pile,
    protocol::{
        catalog::{
            Item,
            Part::{self, *},
            defaults,
        },
        math::*,
        orders::{Op, Order},
        state::{EffectKind, Zone},
    },
    world::World,
};
fn add(w: &mut World, side: usize, parts: &[Part], at: Pos) -> Id {
    let owner = &mut w.players[side];
    let kit = owner.allocate(parts);
    let mut u = owner.create_unit(kit, at, 0, "Стрельбище").unwrap();
    if u.body.air {
        u.body.lift = 24000 - w.field.map.ground(at);
    }
    let id = u.body.id;
    w.units.push(u);
    w.units.sort_by_key(|u| u.body.id);
    w.observe();
    id
}

fn trace(dir: &Path, mut w: World, side: usize, steps: i64) {
    fs::create_dir(dir).unwrap();
    let mut last = 0;
    for _ in 0..steps {
        let view = w.view(side);
        for effect in &view.effects {
            if effect.id > last {
                last = effect.id;
                println!(
                    "{:?} {:?} {} {} {} -> {} {} due {} z {} to {}",
                    effect.kind,
                    effect.weapon,
                    effect.tick,
                    effect.at.x,
                    effect.at.y,
                    effect.end.x,
                    effect.end.y,
                    effect.tick + effect.flight,
                    effect.start_z,
                    effect.end_z
                );
                if effect.kind == EffectKind::Shot {
                    assert!(effect.flight > 0);
                }
            }
        }
        let bytes = serde_json::to_vec(&view).unwrap();
        fs::write(dir.join(format!("{:05}.json", w.tick)), bytes).unwrap();
        w.advance(&[vec![], vec![]]);
    }
}

fn main() {
    let root = env::args_os().nth(1).unwrap();
    let root = Path::new(&root);
    fs::create_dir(root).unwrap();
    let mut w = World::new(73, 2).unwrap();
    w.units.clear();
    let target = pt(40000, 13000);
    let at = target.offset(-45000, 0);
    w.players[1].center.at = target;
    w.players[0].center.at = at.offset(0, -15000);
    w.field.refresh(&w.players);
    let mut parts = defaults()[4].parts.clone();
    parts.extend([Art, AmmoArt, Art, AmmoArt]);
    let gun = add(&mut w, 0, &parts, at);
    add(&mut w, 0, &defaults()[0].parts, target.offset(-16000, 12000));
    let center = w.players[1].center.id;
    w.submit(0, &Order::new(Op::Attack).one(gun).target(center))
        .unwrap();
    w.submit(0, &Order::new(Op::Salvo).one(gun).at(target)).unwrap();
    trace(&root.join("salvo"), w, 0, 56);

    let mut w = World::new(482731, 2).unwrap();
    let worker = w.units[0].body;
    w.piles.push(Pile::new(
        9911,
        worker.at.offset(0, -4000),
        "Укрытие",
        Zone::Local,
        Pos::default(),
        0,
        vec![Item::new(Cpu, 98981321)],
    ));
    w.players[1].center.at = worker.at.offset(12000, 0);
    w.observe();
    w.submit(0, &Order::new(Op::Collect).one(worker.id).target(9911))
        .unwrap();
    trace(&root.join("observer"), w, 1, 86);
}
