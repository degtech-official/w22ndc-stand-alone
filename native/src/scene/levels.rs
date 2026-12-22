//! A zoom only changes the requested detail. Streaming a different level
//! must never remove geometry we already have for the same object.
use super::mesh::Key;

impl Key {
    pub(super) fn substitute(&self, mut last_draw: impl FnMut(&Key) -> Option<u64>) -> Option<Key> {
        use Key::*;
        let alternate = match self {
            Model(name, lod) => {
                let [a, b] = match lod {
                    0 => [1, 2],
                    1 => [0, 2],
                    _ => [1, 0],
                };
                let first = Key::model(name, a);
                let second = Key::model(name, b);
                let x = last_draw(&first);
                let y = last_draw(&second);
                return if y > x { Some(second) } else { x.map(|_| first) };
            }
            Support(i, high) => Support(*i, !high),
            Leg(kind, high) => Leg(*kind, !high),
            CargoBed(kit, high) => CargoBed(*kit, !high),
            Case(high) => Case(!high),
            Wheel(high) => Wheel(!high),
            Fork(high) => Fork(!high),
            Crossmember(kind, high) => Crossmember(*kind, !high),
            Shaft(high) => Shaft(!high),
            Pin(high) => Pin(!high),
            Terrain | Shale | Plane | Cube => return None,
        };
        last_draw(&alternate).map(|_| alternate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zoom_in_and_out_keep_the_last_visible_mesh_until_its_replacement_arrives() {
        for old in 0..=2 {
            for new in 0..=2 {
                if old == new {
                    continue;
                }
                let requested = Key::model("manipulator", new);
                let drawn = Key::model("manipulator", old);
                assert_eq!(
                    requested.substitute(|k| (k == &drawn).then_some(4)),
                    Some(drawn.clone())
                );
                // A less recent third level should not appear for one frame.
                assert_eq!(
                    requested.substitute(|k| Some(if k == &drawn { 4 } else { 1 })),
                    Some(drawn)
                );
            }
        }
        let pin = Key::Pin(false);
        assert_eq!(Key::Pin(true).substitute(|k| (k == &pin).then_some(2)), Some(pin));
        assert_eq!(
            Key::Support(3, false).substitute(|k| (*k == Key::Support(4, true)).then_some(1)),
            None
        );
        assert_eq!(
            Key::model("jet", 0).substitute(|k| (*k == Key::model("locator", 2)).then_some(2)),
            None
        );
        assert_eq!(Key::Terrain.substitute(|_| Some(1)), None);
    }

    // Exercise the real GPU submission before the worker can upload a
    // different mesh. Checking only the final settled image misses the flash.
    #[test]
    fn streaming_zoom_keeps_a_drawn_collector_on_the_screen() {
        use super::super::{Quality, Renderer};
        use egui_wgpu::{RenderState, RendererOptions, WgpuSetup};
        use std::{
            path::Path,
            time::{Duration, Instant},
        };
        let _lock = crate::scene::GRAPHICS_TEST.lock().unwrap();
        let config = crate::window::graphics_config(WgpuSetup::without_display_handle());
        let instance = pollster::block_on(config.wgpu_setup.new_instance());
        let Ok(rs) = pollster::block_on(RenderState::create(
            &config,
            &instance,
            None,
            RendererOptions::default(),
        )) else {
            eprintln!("No offscreen adapter for streaming zoom");
            return;
        };
        let q = Quality {
            models: 2,
            ..Quality::level(0)
        };
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets");
        let mut r = Renderer::new(&rs, &assets, q);
        let unit = w22_protocol::catalog::defaults()
            .into_iter()
            .find(|p| p.id == "MEDIUM")
            .unwrap();
        let mut warm = false;
        for side in [48, 480, 156, 48, 156, 480, 48] {
            let since = Instant::now();
            let mut first = None;
            loop {
                r.preview(&unit.parts, 0, q, [side, side], 0.63, 0.125).unwrap();
                assert!(r.error().is_none(), "{:?}", r.error());
                if warm || !r.busy() {
                    assert!(!r.preparing_preview(), "lost a part during zoom to {side}");
                    let opaque = r.gpu.read_scene().chunks_exact(4).filter(|p| p[3] > 245).count();
                    assert!(opaque as u32 > side * side / 32, "empty image at {side}");
                    let old = *first.get_or_insert(opaque);
                    assert!(
                        opaque * 2 > old && old * 2 > opaque,
                        "coverage at {side}: {old} vs {opaque}"
                    );
                    if !r.busy() {
                        eprintln!(
                            "{} zoom {side}: {old} -> {opaque} opaque pixels",
                            rs.adapter.get_info().name
                        );
                        break;
                    }
                }
                assert!(since.elapsed() < Duration::from_secs(60), "load timeout");
                std::thread::sleep(Duration::from_millis(6));
            }
            warm = true;
        }
    }
}
