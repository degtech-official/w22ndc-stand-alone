use w22_core::{
    protocol::{catalog::Part, snapshot::Cache, state::View},
    vision::look,
    world::World,
};

#[test]
fn repeated_lists_are_local_to_a_side_and_lost_frames_are_rejected() {
    let mut w = World::new(72, 4).unwrap();
    let mut enc = Cache::default();
    let mut dec = Cache::default();
    let p = &mut w.players[0];
    p.warehouse = p.allocate(&[Part::Cpu, Part::Cell, Part::Wave]);
    for pile in &w.piles[..70] {
        look(p, pile, 0, Some(pile.at))
    }
    let mut first = 0;
    for tick in 0..4 {
        w.tick = tick;
        if tick == 2 {
            w.players[0].warehouse[1].charge = 320;
            let pile = &mut w.piles[7];
            let serial = pile.items()[0].id;
            pile.take(serial).unwrap();
            look(&mut w.players[0], pile, tick, Some(pile.at))
        }
        let mut v = w.view(if tick == 3 { 1 } else { 0 });
        let full = serde_json::to_vec(&v).unwrap();
        enc.pack(&mut v);
        let packed = serde_json::to_vec(&v).unwrap();
        match tick {
            0 => {
                first = packed.len();
                assert_eq!(full, packed)
            }
            1 | 2 => {
                assert!(packed.len() < first / 10);
                assert!(Cache::default().unpack(&mut v.clone()).is_err());
                eprintln!("frame {tick} raw {} delta {}", full.len(), packed.len());
            }
            3 => assert_eq!(full, packed),
            _ => unreachable!(),
        }
        let mut v: View = serde_json::from_slice(&packed).unwrap();
        dec.unpack(&mut v).unwrap();
        assert_eq!(serde_json::to_vec(&v).unwrap(), full);
    }
}
