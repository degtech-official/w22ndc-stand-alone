//! Offline renderer regression test using recorded, fully unpacked player
//! views. Only compiled in the Rust test target. No in-game camera mode.
mod measure;

use super::{Display, Quality, Renderer, camera::Camera, frame::Sample};
use egui_wgpu::{RenderState, RendererOptions, WgpuSetup};
use serde::Deserialize;
use std::{fs, path::Path, sync::Arc, time::Instant};
use w22_protocol::{
    math::{pt, seed_number},
    state::View,
    terrain::Map,
};

#[derive(Deserialize)]
struct Report {
    views: Vec<String>,
    quality: u8,
    width: u32,
    height: u32,
    shots: Vec<Shot>,
}
#[derive(Deserialize)]
struct Shot {
    tick: f32,
    at: [i64; 2],
    span: f32,
    tilt: Option<f32>,
}

#[test]
#[ignore = "offscreen GPU test on an unpacked local View trace"]
fn recorded_scene() {
    let path = std::env::var_os("W22_RENDER_REPORT").unwrap();
    let root = Path::new(&path).parent().unwrap();
    let report: Report = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let _lock = crate::scene::GRAPHICS_TEST.lock().unwrap();
    let config = crate::window::graphics_config(WgpuSetup::without_display_handle());
    let instance = pollster::block_on(config.wgpu_setup.new_instance());
    let rs = pollster::block_on(RenderState::create(
        &config,
        &instance,
        None,
        RendererOptions::default(),
    ))
    .unwrap();
    eprintln!("GPU {}", rs.adapter.get_info().name);
    assert!(report.quality <= 2, "expected economy 0, balanced 1 or high 2");
    let mut quality = Quality::level(report.quality);
    quality.scale = 100;
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets");
    let mut renderer = Renderer::new(&rs, &assets, quality);
    let mut views = report
        .views
        .iter()
        .map(|name| serde_json::from_slice::<Box<View>>(&fs::read(root.join(name)).unwrap()).unwrap());
    let mut current = views.next().unwrap();
    let mut previous = None;
    let map = Arc::new(Map::for_sides(
        seed_number(&current.seed).unwrap(),
        current.participants,
    ));
    let mut cam = Camera::new(map, current.home.at);
    let area = egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(report.width as f32, report.height as f32),
    );
    let mut last = -1.;
    let start = Instant::now();
    for (i, s) in report.shots.into_iter().enumerate() {
        assert!(s.tick >= last && s.span >= 780.);
        while (current.tick as f32) < s.tick {
            renderer.salvage.sync(&current);
            renderer.prints.sync(&current, &mut renderer.rigs);
            renderer.payloads.sync(&current);
            let next = views.next().expect("view trace ended before the last sample");
            assert!(next.tick > current.tick && next.side == current.side && next.seed == current.seed);
            previous = Some(current);
            current = next;
        }
        let since = previous.as_ref().map_or(0., |p| (s.tick - p.tick as f32) / 60.);
        let frame = Sample::new(&current, previous.as_deref(), since, 1.);
        assert!((frame.tick - s.tick).abs() < 0.001);
        let point = pt(s.at[0], s.at[1]);
        cam.set(point, s.span);
        cam.span = s.span;
        cam.resize(area, quality.distance);
        if let Some(deg) = s.tilt {
            (cam.sin, cam.cos) = deg.to_radians().sin_cos();
        }
        let draw = |renderer: &mut Renderer| {
            renderer.field(Display {
                state: &current,
                frame: &frame,
                camera: &cam,
                quality,
                dt: 0.,
                reduced: false,
                opened: false,
                pixels: 1.,
            })
        };
        draw(&mut renderer);
        let timeout = Instant::now();
        while renderer.busy() {
            assert!(timeout.elapsed().as_secs() < 90, "load timeout");
            rs.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(8));
            draw(&mut renderer);
        }
        let data = renderer.gpu.read_scene();
        let [w, h] = renderer.gpu.scene_size();
        assert!(
            w >= report.width && h >= report.height,
            "unexpected low-res frame"
        );
        assert!(data.chunks_exact(4).any(|p| p[0] != data[0] || p[1] != data[1]));
        let buffer = image::RgbaImage::from_raw(w, h, data).expect("GPU readback extent");
        // Close-ups at high quality intentionally render above display
        // resolution. Capture the filtered image the player actually sees.
        let output = if (w, h) == (report.width, report.height) {
            buffer
        } else {
            image::imageops::resize(
                &buffer,
                report.width,
                report.height,
                image::imageops::FilterType::Triangle,
            )
        };
        output.save(root.join(format!("frame-{i:04}.png"))).unwrap();
        if i % 10 == 0 {
            eprintln!(
                "scene {i} tick {} elapsed {:.1}",
                frame.tick,
                start.elapsed().as_secs_f32()
            );
        }
        last = s.tick;
    }
}
