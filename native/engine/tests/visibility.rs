use w22_core::{
    protocol::{math::*, state::*},
    world::World,
};

fn cell(p: Pos) -> usize {
    (((p.y + EDGE) / CELL) * GRID as i64 + (p.x + EDGE) / CELL) as usize
}
#[test]
fn a_rock_is_visible_but_its_far_side_remains_hidden() {
    let mut w = World::new(73, 2).unwrap();
    w.units.clear();
    let eye = pt(3000, 3000);
    let stone = pt(15000, 3000);
    let shadow = pt(27000, 3000);
    w.players[0].center.at = eye;
    w.players[0].explored.fill(0);
    w.field.refresh(&w.players);
    w.field.cover.push(Block::new(9991, stone, 3300, 3600, 17000));
    w.observe();
    let hidden = w.view(0);
    assert_eq!(hidden.grid[cell(stone)], 2);
    assert_eq!(hidden.grid[cell(shadow)], 0);
    assert_eq!(hidden.grid[cell(eye)], 2);
    w.field.cover.pop();
    w.observe();
    assert_eq!(w.view(0).grid[cell(shadow)], 2);
    w.field.cover.push(Block::new(9991, stone, 3300, 3600, 17000));
    w.observe();
    assert_eq!(w.view(0).grid[cell(shadow)], 1);
    let mut snap = w.clone();
    snap.observe();
    assert_eq!(w.view(0).grid, snap.view(0).grid);
    assert_eq!(w.digest(), snap.digest());
    w.players[0].eliminated = true;
    assert!(!w.view(0).grid.contains(&2));
}
#[test]
fn an_artillery_round_remains_in_the_view_for_the_whole_flight() {
    use w22_core::{protocol::catalog::Weapon, world::Flash};
    let mut w = World::new(132, 2).unwrap();
    w.fx += 1;
    let at = w.players[0].center.at;
    w.effects.push(Flash {
        audience: 1,
        effect: Effect {
            id: w.fx,
            tick: 0,
            kind: EffectKind::Shot,
            at,
            end: at.offset(40000, 0),
            source: 1,
            station: 1,
            hit: 0,
            start_z: 500,
            end_z: 50,
            flight: 168,
            weapon: Some(Weapon::Art),
        },
    });
    for _ in 0..168 {
        w.step()
    }
    assert!(w.view(0).effects.iter().any(|e| e.flight == 168));
    assert!(!w.view(1).effects.iter().any(|e| e.flight == 168));
    for _ in 0..12 {
        w.step()
    }
    assert!(!w.view(0).effects.iter().any(|e| e.flight == 168));
}
