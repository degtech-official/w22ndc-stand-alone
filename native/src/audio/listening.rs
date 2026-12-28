//! A short offline pass through the same stream used by the output device.
//! No audio device is required for CI.
use super::*;

#[test]
fn field_mix_keeps_effects_and_score_independent() {
    use Cue::*;
    let (tx, rx) = bounded(64);
    let mut mix = Mix::new(rx);
    for (i, cue) in CUES.into_iter().enumerate() {
        assert_eq!(cue as usize, i);
    }
    let mut effects = Ambience::default();
    effects.field(0.75);
    for (slot, pan) in [
        (Machine::Factory, 0.2),
        (Machine::Track, -0.8),
        (Machine::Turbine, 0.5),
        (Machine::Spider, -0.3),
    ] {
        effects.add(slot, 0.93, pan);
    }
    tx.send(Message::Levels(Levels {
        fx: 65,
        music: 0,
        battle: true,
    }))
    .unwrap();
    tx.send(Message::Field(Mood::Fight, effects)).unwrap();
    assert!(mix.by_ref().take(SECOND / 2).any(|s| s.abs() > 0.012));
    tx.send(Message::Levels(Levels {
        fx: 0,
        music: 36,
        battle: true,
    }))
    .unwrap();
    tx.send(Message::Cue(Trigger {
        sample: Art as usize,
        level: 1.,
        pan: 1.,
    }))
    .unwrap();
    let mut music = 0.;
    for sample in mix.by_ref().skip(SECOND).take(SECOND * 2) {
        music += sample * sample;
    }
    assert_eq!(mix.fx, 0.);
    assert!(music > 0.1);
    tx.send(Message::Levels(Levels::default())).unwrap();
    assert!(mix.skip(SECOND * 2).take(SECOND).all(|s| s == 0.));
}

#[test]
#[ignore = "optional listening copy for the release mix"]
fn preview() {
    use Cue::*;
    let (tx, rx) = bounded(64);
    let mut mix = Mix::new(rx);
    let cues = [
        (4, Click, 0.),
        (11, Order, 0.),
        (24, Sweep, 0.4),
        (42, Extend, -0.35),
        (55, Secure, -0.35),
        (70, Service, 0.17),
        (76, Latch, -0.3),
        (87, Retract, -0.3),
        (94, Drop, 0.27),
        (103, Arrival, 0.),
        (130, Light, -0.48),
        (132, Zip, 0.),
        (134, Nick, 0.55),
        (138, Light, -0.48),
        (141, Clang, 0.52),
        (147, Reload, -0.41),
        (156, Aa, 0.4),
        (161, Nick, -0.46),
        (170, Precision, -0.5),
        (173, Pierce, 0.47),
        (188, Medium, -0.69),
        (191, Impact, 0.57),
        (197, Medium, -0.69),
        (200, Dust, 0.54),
        (210, Heavy, 0.8),
        (213, Pass, 0.),
        (215, Hull, -0.58),
        (229, Alert, 0.),
        (240, Art, -0.75),
        (259, Incoming, 0.45),
        (269, Explosion, 0.54),
        (290, Light, 0.4),
        (293, Heavy, -0.7),
        (294, Nick, -0.2),
        (296, Aa, 0.2),
        (297, Explosion, 0.3),
        (311, Art, -0.8),
        (328, Incoming, 0.57),
        (338, Explosion, 0.59),
        (361, Success, 0.),
    ];
    let mut data = Vec::new();
    tx.send(Message::Levels(Levels {
        fx: 65,
        music: 36,
        battle: true,
    }))
    .unwrap();
    for n in 0..400 {
        let mut field = Ambience::default();
        field.field(0.6);
        if n < 113 {
            field.add(Machine::Factory, 0.64, 0.21);
        }
        if (10..48).contains(&n) {
            field.add(Machine::Track, 0.91, (n - 47) as f32 / 42.);
        }
        if (100..145).contains(&n) {
            field.add(Machine::Turbine, 0.84, (n - 122) as f32 / 24.);
        }
        let mood = match n {
            0..100 | 360.. => Mood::Explore,
            100..130 => Mood::Contact,
            130..226 => Mood::Fight,
            _ => Mood::Assault,
        };
        tx.send(Message::Field(mood, field)).unwrap();
        for &(at, cue, pan) in &cues {
            if n == at {
                tx.send(Message::Cue(Trigger {
                    sample: cue as usize,
                    level: 0.87,
                    pan,
                }))
                .unwrap();
            }
        }
        if n == 393 {
            tx.send(Message::Levels(Levels::default())).unwrap();
        }
        for x in mix.by_ref().take(SECOND / 5) {
            assert!(x.is_finite() && x.abs() < 1.);
            data.extend_from_slice(&((x * 32767.) as i16).to_le_bytes());
        }
    }
    assert_eq!(data.len(), SECOND * 4 * 40);
    if let Some(target) = std::env::var_os("W22_TEST_MIX") {
        use std::io::Write;
        std::fs::File::create_new(target)
            .unwrap()
            .write_all(&data)
            .unwrap();
    }
}
