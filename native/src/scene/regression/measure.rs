//! Reproducible, renderer-only load. The source is the player's first
//! unpacked observation. Copies never enter a game, recording or MCP.
use super::*;
use crate::adaptive::Path as Work;
use w22_protocol::math::Pos;

fn percentile(values: &mut [f32], percent: usize) -> f32 {
    if values.is_empty() {
        return f32::NAN;
    }
    values.sort_unstable_by(f32::total_cmp);
    values[(values.len() * percent).div_ceil(100) - 1]
}

struct Convoy {
    current: View,
    previous: View,
    camera: Camera,
    frame: usize,
}

impl Convoy {
    fn new(input: &View, n: usize, map: Arc<Map>, q: Quality) -> Self {
        let mut current = input.clone();
        let base = current
            .units
            .iter()
            .find(|u| !u.body.air)
            .expect("no ground unit")
            .clone();
        let at = current.home.at.offset(84000, -67000);
        let mut camera = Camera::new(map, at);
        // The extra 24-drone pass is a closer view of the individual treads.
        camera.set(at, if n == 24 { 36500. } else { 74000. });
        camera.resize(
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1920., 1080.)),
            q.distance,
        );
        assert!(!camera.icons);
        current.piles.clear();
        current.contacts.clear();
        current.units.clear();
        let cols = if n == 24 { 8 } else { n.min(16) };
        let rows = n.div_ceil(cols);
        for i in 0..n {
            let mut u = base.clone();
            u.body.id = 30000 + i as i64;
            u.body.heading = 0;
            u.body.travel = 0;
            u.body.at = at.offset(
                (2 * (i % cols) as i64 + 1 - cols as i64) * 3500,
                (2 * (i / cols) as i64 + 1 - rows as i64) * 3500,
            );
            assert!(camera.contains(u.body.at, 0));
            current.units.push(u);
        }
        let previous = current.clone();
        Self {
            current,
            previous,
            camera,
            frame: 0,
        }
    }

    fn draw(&mut self, r: &mut Renderer, quality: Quality) {
        let sub = self.frame % 6;
        if sub == 0 {
            std::mem::swap(&mut self.previous, &mut self.current);
            self.current.tick = self.previous.tick + 6;
            for (u, last) in self.current.units.iter_mut().zip(&self.previous.units) {
                u.body.at.x = last.body.at.x + 450;
                u.body.travel = last.body.travel + 450;
            }
        }
        self.camera.set(
            Pos {
                x: self.camera.at.x + 75,
                y: self.camera.at.y,
            },
            self.camera.span,
        );
        let frame = Sample::new(&self.current, Some(&self.previous), (sub + 1) as f32 / 60., 1.);
        assert_eq!(frame.actors.len(), self.current.units.len());
        r.field(Display {
            state: &self.current,
            frame: &frame,
            camera: &self.camera,
            quality,
            dt: 1. / 60.,
            reduced: false,
            opened: false,
            pixels: 1.,
        });
        self.frame += 1;
    }
}

// Explicit synchronisation is limited to this offscreen measurement. A
// frame includes submitting its render pass and waiting for the GPU. The
// window, UI, simulation and presentation to the monitor are excluded.
#[test]
#[ignore = "hardware measurement with a local, unpacked initial View"]
fn field_cost() {
    let source = std::env::var_os("W22_FIELD_VIEW").unwrap();
    let input: View = serde_json::from_slice(&fs::read(source).unwrap()).unwrap();
    assert_eq!(input.tick, 0);
    let sample = std::env::var("W22_FIELD_FRAMES")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(180)
        .clamp(60, 600);
    let map = Arc::new(Map::for_sides(
        seed_number(&input.seed).unwrap(),
        input.participants,
    ));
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
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets");
    let adapter = rs.adapter.get_info();
    eprintln!("GPU {} {:?} frames {sample}", adapter.name, adapter.backend);
    let flush = || rs.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    eprintln!("cost,quality,drones,mode,scale,submit50,submit95,gpu50,gpu95,serial50,serial95");
    for level in 0..=2 {
        let q = Quality::level(level);
        let mut renderer = Renderer::new(&rs, &assets, q);
        for (n, mode) in [
            (1, Work::Balanced),
            (32, Work::Balanced),
            (64, Work::Balanced),
            (128, Work::Balanced),
            (128, Work::Processor),
            (128, Work::Graphics),
            (24, Work::Balanced),
            (24, Work::Processor),
            (24, Work::Graphics),
        ] {
            if (n == 24 || mode != Work::Balanced) && level != 1 {
                continue;
            }
            renderer.set_plan(mode);
            let mut convoy = Convoy::new(&input, n, map.clone(), q);
            let begin = Instant::now();
            let mut stable = 0;
            while stable < 25 {
                assert!(begin.elapsed().as_secs() < 120, "prepare timeout");
                convoy.draw(&mut renderer, q);
                flush();
                if renderer.busy() {
                    stable = 0;
                } else {
                    stable += 1;
                }
            }
            assert!(renderer.error().is_none(), "{:?}", renderer.error());
            let mut serial = Vec::new();
            let mut cpu = Vec::new();
            let mut gpu = Vec::new();
            renderer.take_gpu_time();
            for _ in 0..sample {
                let t = Instant::now();
                convoy.draw(&mut renderer, q);
                cpu.push(t.elapsed().as_secs_f32() * 1000.);
                flush();
                serial.push(t.elapsed().as_secs_f32() * 1000.);
                if let Some(ms) = renderer.take_gpu_time() {
                    gpu.push(ms);
                }
            }
            assert!(renderer.error().is_none());
            eprintln!(
                "cost,{level},{n},{mode:?},{},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3}",
                q.scale,
                percentile(&mut cpu, 50),
                percentile(&mut cpu, 95),
                percentile(&mut gpu, 50),
                percentile(&mut gpu, 95),
                percentile(&mut serial, 50),
                percentile(&mut serial, 95)
            );
        }
    }
}
