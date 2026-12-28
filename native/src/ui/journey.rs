//! Exercises visible controls through egui's input queue. Run with the
//! unmodified release core in W22_RELEASE_CORE, or after a local debug build.
use super::*;
use egui::{Event, Modifiers, PointerButton, Pos2, RawInput};
use egui_wgpu::{RendererOptions, WgpuSetup};
use std::{env, fs, process::Command, thread};
use w22_protocol::{
    catalog::Part,
    release::{CORE, approval_dir},
    user,
};

mod ammunition;
mod controller;
mod design;
mod duel;
mod fabrication_run;
mod feedback;
mod objectives;
mod party;
mod reunion;
mod saves;

// A packaged adapter ignores developer overrides. Give both processes
// the same OS-specific profile under a temporary home.
fn isolated(home: &std::path::Path) -> PathBuf {
    #[cfg(not(windows))]
    let home = home.join("Library/Application Support");
    home.join("W22NDC Stand-alone")
}

#[test]
#[ignore = "runs a real match with an isolated profile and a graphics device"]
fn player_controls() {
    let source = env::current_exe().unwrap();
    let dir = source.parent().unwrap();
    if env::var_os("W22_CONTROL_SESSION").as_deref() != Some(dir.as_os_str()) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let core = env::var_os("W22_RELEASE_CORE")
            .map(PathBuf::from)
            .unwrap_or_else(|| dir.parent().unwrap().join(CORE))
            .canonicalize()
            .unwrap();
        let approval = approval_dir(&core).unwrap();
        let local = root.join(source.file_name().unwrap());
        fs::copy(&source, &local).unwrap();
        fs::copy(&core, root.join(CORE)).unwrap();
        for name in ["rules.json", "rules.sig"] {
            if approval.join(name).is_file() {
                fs::copy(approval.join(name), root.join(name)).unwrap();
            }
        }
        let home = root.join("User");
        let profile = isolated(&home);
        fs::create_dir_all(&profile).unwrap();
        let _lock = crate::scene::GRAPHICS_TEST.lock().unwrap();
        let status = Command::new(local)
            .env("W22_CONTROL_SESSION", root)
            .env("W22_TEST_PROFILE", &profile)
            .env("HOME", &home)
            .env("LOCALAPPDATA", &home)
            .env_remove("W22_TEST_PAGE")
            .env_remove("W22_TEST_CAPTURE")
            .args([
                "--ignored",
                "--exact",
                "ui::journey::player_controls",
                "--nocapture",
            ])
            .status()
            .unwrap();
        assert!(status.success(), "{status}");
        return;
    }
    let home = dir.join("User");
    let destination = isolated(&home);
    assert_eq!(user::data().unwrap(), destination);
    for key in ["LOCALAPPDATA", "HOME"] {
        assert_eq!(env::var_os(key).as_deref(), Some(home.as_os_str()));
    }
    assert_eq!(fs::read_dir(destination).unwrap().count(), 0);
    run(dir.join("rules.sig").is_file())
}

struct Session {
    mac_mouse: Option<crate::window::MacMouse>,
    ctx: Context,
    app: Client,
    area: Rect,
    density: f32,
    origin: Instant,
    t: f64,
    target: Option<wgpu::Texture>,
    frame_start: Instant,
}
impl Session {
    fn new() -> Self {
        let config = crate::window::graphics_config(WgpuSetup::without_display_handle());
        let inst = pollster::block_on(config.wgpu_setup.new_instance());
        let graphics = pollster::block_on(RenderState::create(
            &config,
            &inst,
            None,
            RendererOptions::default(),
        ))
        .unwrap();
        graphics.device.set_device_lost_callback(|reason, message| {
            eprintln!("Graphics device {reason:?}: {message}");
        });
        let gpu = graphics.adapter.get_info();
        eprintln!("{} {:?}, {:?}", gpu.name, gpu.backend, crate::scene::DEPTH);
        let ctx = Context::default();
        skin::setup(&ctx);
        let app = Client::new(&ctx, graphics, false).unwrap();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(1366., 768.));
        Self {
            mac_mouse: None,
            ctx,
            app,
            area,
            density: 1.,
            origin: Instant::now(),
            t: 0.,
            target: None,
            frame_start: Instant::now(),
        }
    }
    fn frame(&mut self, events: Vec<Event>) {
        self.t = (self.t + 1. / 60.).max(self.origin.elapsed().as_secs_f64());
        let mut input = RawInput {
            screen_rect: Some(self.area),
            time: Some(self.t),
            events,
            focused: true,
            ..Default::default()
        };
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(self.density);
        self.frame_start = Instant::now();
        let mut result = self.ctx.run_ui(input, |ui| {
            self.app.show(ui);
            if let Some(mouse) = &mut self.mac_mouse {
                assert!(self.app.playing_field());
                mouse.paint(ui.ctx(), self.app.attack_cursor());
            }
        });
        let rs = &self.app.graphics;
        let mut renderer = rs.renderer.write();
        for (id, deltas) in result.textures_delta.set.drain() {
            for delta in deltas {
                renderer.update_texture(&rs.device, &rs.queue, id, &delta)
            }
        }
        assert!(!result.shapes.is_empty(), "{:?}", self.app.page);
        let jobs = self.ctx.tessellate(result.shapes, result.pixels_per_point);
        let physical = self.area.size() * result.pixels_per_point;
        let dims = [physical.x.round() as u32, physical.y.round() as u32];
        let size = wgpu::Extent3d {
            width: dims[0],
            height: dims[1],
            depth_or_array_layers: 1,
        };
        if self.target.as_ref().is_none_or(|t| t.size() != size) {
            self.target = Some(rs.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Test playfield"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: rs.target_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            }));
        }
        let view = self.target.as_ref().unwrap().create_view(&Default::default());
        let mut encoder = rs.device.create_command_encoder(&Default::default());
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: dims,
            pixels_per_point: result.pixels_per_point,
        };
        let commands = renderer.update_buffers(&rs.device, &rs.queue, &mut encoder, &jobs, &screen);
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        renderer.render(&mut pass.forget_lifetime(), &jobs, &screen);
        rs.queue.submit(commands.into_iter().chain([encoder.finish()]));
        for id in result.textures_delta.free.drain() {
            renderer.free_texture(&id);
        }
        drop(renderer);
        self.app
            .graphics
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
    }
    // Optional real game frames for manual layout checks. The directory
    // must exist. Test profiles are otherwise always temporary.
    fn capture(&mut self, label: &str) {
        let Some(dir) = env::var_os("W22_JOURNEY_FRAMES") else {
            return;
        };
        let dir = PathBuf::from(dir);
        assert!(dir.is_absolute() && dir.is_dir());
        self.idle();
        let texture = self.target.as_ref().unwrap();
        let pixels = crate::scene::read_rgba(&self.app.graphics, texture);
        image::save_buffer(
            dir.join(format!("{label}.png")),
            &pixels,
            texture.width(),
            texture.height(),
            image::ColorType::Rgba8,
        )
        .unwrap();
        // This opening is well inside the plateau. Any background clear
        // pixels in the middle of the scene indicate lost terrain coverage.
        if matches!(label, "01-start" | "21b-ranges") {
            let (w, h) = (texture.width() as usize, texture.height() as usize);
            let mut missing = 0;
            let mut seen = 0;
            for y in h / 4..h * 3 / 4 {
                for pixel in pixels[4 * (y * w + w / 5)..4 * (y * w + w * 4 / 5)].chunks_exact(4) {
                    seen += 1;
                    if pixel[0].abs_diff(5) <= 1 && pixel[1].abs_diff(15) <= 1 && pixel[2].abs_diff(32) <= 1 {
                        missing += 1;
                    }
                }
            }
            eprintln!("{label} field gaps {missing}/{seen}");
            assert!(missing * 50 < seen, "lost terrain in {label}");
        }
    }
    fn idle(&mut self) {
        self.frame(vec![])
    }
    fn wait(&mut self, hint: &str, ready: impl Fn(&Client) -> bool) {
        let now = Instant::now();
        while !ready(&self.app) {
            assert!(
                now.elapsed().as_secs() < if hint.starts_with("wait ") { 6 } else { 90 },
                "{hint} {:?} {:?} {:?}",
                self.app.page,
                self.app.toast,
                self.app.view.as_deref().map(|v| v.tick)
            );
            thread::sleep(Duration::from_millis(32));
            self.idle();
        }
        self.idle();
        eprintln!(
            "{hint} {:?} {:?}",
            self.app.page,
            self.app.view.as_deref().map(|v| v.tick)
        );
    }
    fn click(&mut self, id: impl std::hash::Hash + std::fmt::Debug) {
        self.idle();
        self.idle();
        let rect = self
            .ctx
            .read_response(egui::Id::unique(&id))
            .unwrap_or_else(|| panic!("no widget {id:?} on {:?}", self.app.page))
            .interact_rect;
        assert!(
            rect.is_positive() && self.area.contains(rect.center()),
            "{id:?} {rect:?}"
        );
        self.at(rect.center(), PointerButton::Primary);
    }
    fn at(&mut self, pos: Pos2, button: PointerButton) {
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.idle()
    }
    fn key(&mut self, key: Key, command: bool) {
        let modifiers = if command {
            Modifiers::COMMAND
        } else {
            Modifiers::NONE
        };
        self.modified_key(key, modifiers)
    }
    fn modified_key(&mut self, key: Key, modifiers: Modifiers) {
        self.frame(vec![Event::ModifiersChanged(modifiers)]);
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: false,
                modifiers,
            }]);
        }
        self.frame(vec![Event::ModifiersChanged(Modifiers::NONE)])
    }
    fn page(&mut self, which: Page) {
        let hint = format!("wait {which:?}");
        self.wait(&hint, |c| c.page == which)
    }
}

fn run(approved: bool) {
    let mut s = Session::new();
    s.wait("core", |c| c.core_ready);
    assert_eq!(s.app.online, approved);
    if env::var_os("W22_CONTROL_REUNION").is_some() {
        return reunion::exercise(&mut s);
    }
    if env::var_os("W22_CONTROL_FABRICATION").is_some() {
        return fabrication_run::exercise(&mut s);
    }
    if env::var_os("W22_CONTROL_FEEDBACK").is_some() {
        return feedback::exercise(&mut s);
    }
    if env::var_os("W22_CONTROL_SAVES").is_some() {
        return saves::exercise(&mut s);
    }
    if env::var_os("W22_CONTROL_WORKBENCH").is_some() {
        return design::workbench(&mut s);
    }
    if env::var_os("W22_CONTROL_DESIGN").is_some() {
        return design::exercise(&mut s);
    }
    if env::var_os("W22_CONTROL_LARGE_UI").is_some() {
        return design::magnified(&mut s);
    }
    if env::var_os("W22_CONTROL_BRIEF").is_some() {
        return objectives::exercise(&mut s);
    }
    if env::var_os("W22_CONTROL_PRESET").is_some() {
        return real_preset(&mut s);
    }
    if env::var_os("W22_CONTROL_ROSTER").is_some() {
        return party::roster(&mut s);
    }
    if env::var_os("W22_CONTROL_PARTY").is_some() {
        return party::exercise(&mut s);
    }
    if env::var_os("W22_CONTROL_DUEL").is_some() {
        return duel::exercise(&mut s);
    }
    if let Ok(hash) = env::var("W22_CHECK_PUBLIC_RELEASE") {
        return channel(&mut s, hash);
    }
    if env::var_os("W22_PRESENT_NOTICES").is_some() {
        return notice_views(&mut s);
    }
    if let Some(bin) = env::var_os("W22_CONTROL_MCP") {
        return controller::exercise(&mut s, std::path::Path::new(&bin));
    }
    let mixed = env::var_os("W22_CONTROL_BATTERY").is_some();
    if mixed || env::var_os("W22_CONTROL_MAGAZINES").is_some() {
        return ammunition::exercise(&mut s, mixed);
    }
    if env::var_os("W22_CONTROL_CRANE").is_some() {
        return hauling(&mut s);
    }
    s.wait("movie", |c| c.reel.as_ref().is_some_and(|r| r.ready()));
    s.click("play-film");
    assert!(s.app.cinema);
    s.key(Key::Escape, false);
    assert!(!s.app.cinema);
    if s.app.assets.join("menu/night.mjpeg").is_file() {
        assert!(s.app.profile.studio_day);
        s.click("switch-film");
        assert!(!Profile::load().studio_day);
        s.click("switch-film");
        assert!(Profile::load().studio_day);
    }
    s.area = Rect::from_min_size(Pos2::ZERO, vec2(960., 600.));
    s.click(("row", 4usize));
    s.page(Page::Settings);
    s.click(("bind", 0usize));
    s.key(Key::A, false); // Already assigned to Attack.
    s.key(Key::Y, false);
    s.click(("preferences", "Изображение"));
    s.page(Page::Graphics);
    s.click("gentle");
    s.click("preferences-save");
    s.page(Page::Home);
    let loaded = Profile::load();
    assert_eq!(loaded.key("move"), "Y");
    assert_eq!(loaded.key("attack"), "A");
    assert!(loaded.reduced);
    s.click(("row", 2usize));
    s.page(Page::Presets);
    let initial = s.app.profile.projects.clone();
    assert_eq!(initial.len(), 6);
    assert!(initial.iter().all(|p| p.best));
    s.click("choose-best");
    s.click("copy-blueprint");
    let saved = Profile::load();
    assert_eq!(saved.projects.len(), initial.len() + 1, "{:?}", s.app.toast);
    assert!(!saved.projects.last().unwrap().best);
    assert_eq!(&saved.projects[..initial.len()], initial.as_slice());
    s.click("editor-close");
    s.page(Page::Home);
    s.area = Rect::from_min_size(Pos2::ZERO, vec2(1366., 768.));
    s.click(("row", 0usize));
    s.page(Page::Create);
    s.click(("match-type", 1usize));
    assert!(s.app.connect.local);
    s.click(("capacity", 2usize));
    assert_eq!(s.app.connect.seats, 4);
    s.click(("capacity", 0usize));
    let seed = s.app.connect.seed.clone();
    s.click("connect");
    s.page(Page::Lobby);
    assert_eq!(s.app.room.as_ref().unwrap().seed, seed);
    s.click("start");
    s.page(Page::Battle);
    s.wait("terrain", |c| c.scene.as_ref().is_some_and(|r| !r.busy()));
    let initial_machines = s.app.battle.as_ref().unwrap().spawn.clone();
    let worker = initial_machines[0].id;
    battle::check_selection(s.app.view.as_deref().unwrap());
    s.wait("automatic collection", |c| {
        c.view
            .as_ref()
            .and_then(|v| v.unit(worker))
            .is_some_and(|u| u.program.is_some_and(|p| p.op == Op::Collect && !p.repeat))
    });
    let enabled = |c: &Client| {
        let u = c.view.as_ref().unwrap().unit(worker).unwrap();
        c.battle.as_ref().unwrap().harvest.enabled(u)
    };
    assert!(enabled(&s.app));
    s.capture("00-harvest-on");
    s.click(("act", 6usize));
    s.wait("automatic collection disabled", |c| {
        !enabled(c)
            && c.view
                .as_ref()
                .and_then(|v| v.unit(worker))
                .is_some_and(|u| u.program.is_none())
    });
    s.capture("00-harvest-off");
    s.key(Key::G, false);
    assert!(enabled(&s.app));
    s.key(Key::G, false);
    assert!(!enabled(&s.app));
    s.wait("outbound interrupted", |c| {
        c.view.as_ref().unwrap().unit(worker).unwrap().program.is_none()
    });
    // The latency exercise moves the scout. Keep the original spawn for the rematch.
    if let Ok(repetitions) = env::var("W22_CONTROL_SAMPLES") {
        measure_input(&mut s, repetitions.parse::<usize>().unwrap().clamp(1, 100))
    }
    let (id, unit, pile_id) = {
        let v = s.app.view.as_deref().unwrap();
        let cam = &s.app.battle.as_ref().unwrap().cam;
        let u = v.units.iter().find(|u| u.component(Part::Manipulator)).unwrap();
        let b = u.body;
        // The chassis pile on this seed yields an XS assembly.
        let p = v
            .piles
            .iter()
            .find(|p| p.id == 2005 && !p.empty && cam.contains(p.at, 0))
            .unwrap();
        (b.id, cam.project(b.at, b.lift + b.height / 2), p.id)
    };
    s.at(unit, PointerButton::Primary);
    assert_eq!(s.app.battle.as_ref().unwrap().selection, [id]);
    s.key(Key::Num6, true);
    assert_eq!(s.app.battle.as_ref().unwrap().groups[6], [id]);
    s.key(Key::Num2, false);
    assert_ne!(s.app.battle.as_ref().unwrap().selection, [id]);
    s.key(Key::Num6, false);
    assert_eq!(s.app.battle.as_ref().unwrap().selection, [id]);
    s.key(Key::Y, false);
    assert_eq!(s.app.battle.as_ref().unwrap().mode, Some(Op::Move));
    s.key(Key::Escape, false);
    assert!(s.app.battle.as_ref().unwrap().mode.is_none());
    source_parts(&mut s, id);
    s.key(Key::Space, false);
    let at = s.app.view.as_deref().unwrap().site(pile_id).unwrap().at;
    let cam = &s.app.battle.as_ref().unwrap().cam;
    let pile = cam.project(at, 740);
    if !cam.area.shrink(22.).contains(pile) {
        s.key(Key::Tab, false);
    }
    let b = s.app.battle.as_ref().unwrap();
    let overview = b.cam.icons;
    let pile = b.cam.project(at, 740);
    s.at(pile, PointerButton::Secondary);
    if overview {
        s.key(Key::Tab, false);
    }
    s.wait("order", |c| {
        c.view
            .as_ref()
            .unwrap()
            .unit(id)
            .is_some_and(|u| !u.queue.is_empty() || !u.cargo.is_empty())
    });
    s.key(Key::Tab, false);
    assert!(s.app.battle.as_ref().unwrap().cam.icons);
    s.key(Key::Tab, false);
    assert!(!s.app.battle.as_ref().unwrap().cam.icons);
    assert!(s.ctx.memory(|m| m.focused().is_none()));
    s.key(Key::Space, false);
    s.key(Key::B, false);
    s.page(Page::Workshop);
    s.click("alter");
    s.click("choose-best");
    s.click("editor-close");
    s.page(Page::Battle);
    assert_eq!(s.app.profile.projects, saved.projects);
    assert_eq!(Profile::load().projects, saved.projects);
    s.key(Key::Escape, false);
    s.page(Page::Pause);
    s.wait("paused", |c| c.paused);
    s.click(("session-speed", 3usize));
    s.wait("speed", |c| c.rate == 8);
    s.click("resume");
    s.page(Page::Battle);
    s.wait("cargo", |c| {
        c.view
            .as_ref()
            .unwrap()
            .unit(id)
            .is_some_and(|u| !u.cargo.is_empty())
    });
    s.key(Key::F2, false);
    s.capture("06-gathering");
    s.wait("delivered", |c| {
        c.view.as_ref().unwrap().log.iter().any(|e| e.code == "DELIVERED")
    });
    s.capture("07-delivered");
    s.click("tracking-close");
    assert!(!s.app.battle.as_ref().unwrap().tracking());
    let test_gate = env::var_os("W22_CONTROL_GATE").is_some();
    if test_gate {
        occupy_exit(&mut s, id)
    }
    s.key(Key::B, false);
    s.page(Page::Workshop);
    s.click(("project", "SCOUT"));
    s.click("alter");
    s.click(("remove", 4usize));
    s.click("build-once");
    s.wait("build", |c| {
        c.view.as_ref().unwrap().lines.iter().any(|l| l.job.is_some())
    });
    s.click("editor-close");
    s.page(Page::Battle);
    if test_gate {
        clear_exit(&mut s, id)
    }
    s.wait("exit", |c| c.view.as_ref().unwrap().stats.built > 0);
    s.capture("09-built");
    let outcome = s.app.view.as_deref().unwrap();
    assert_eq!(outcome.units.len(), 3);
    assert_eq!(outcome.units.last().unwrap().parts.len(), 5);
    assert_eq!(s.app.battle.as_ref().unwrap().groups[2].len(), 2);
    dispatch_checks(outcome);
    regroup(&mut s);
    s.capture("10-group");
    s.click(("squad-tab", 1usize));
    s.capture("10b-roles");
    s.click(("squad-row", 1usize, 1usize));
    let b = s.app.battle.as_ref().unwrap();
    assert_eq!(b.selection.len(), 2);
    assert!(!b.selection.contains(&id));
    s.key(Key::Num8, false);
    assert_eq!(s.app.battle.as_ref().unwrap().selection.len(), 3);
    s.click(("squad-tab", 2usize));
    s.capture("10c-service");
    s.click(("squad-tab", 0usize));
    // Open the palette from the primary toolbar with three different hulls.
    s.click(("act", 9usize));
    assert_eq!(s.app.battle.as_ref().unwrap().mode, Some(Op::Formation));
    s.click(("formation", 1usize));
    s.click("march-wider");
    s.click("march-wait");
    let (to, _) = assembly_point(&s);
    s.frame(vec![Event::PointerMoved(to)]);
    s.capture("10a-formation");
    s.key(Key::Escape, false);
    assert!(s.app.battle.as_ref().unwrap().mode.is_none());
    if env::var_os("W22_CONTROL_GUARD").is_some() {
        protect_supply(&mut s, id)
    }
    assert_eq!(Profile::load().projects, saved.projects);
    let outcome = if env::var_os("W22_FULL_MATCH").is_some() {
        let result = full_game(&mut s);
        s.wait("result film", |c| c.reel.as_ref().is_some_and(|r| r.ready()));
        design::review(&mut s, "11-results");
        s.click("top-theme");
        assert!(s.app.profile.light);
        design::review(&mut s, "11-light-results");
        s.click("result-sides");
        s.wait("standings", |c| c.sessions.show_report && c.reel.is_none());
        design::review(&mut s, "11b-light-standings");
        s.click("top-theme");
        assert!(!s.app.profile.light);
        design::review(&mut s, "11b-standings");
        s.key(Key::Escape, false);
        assert!(!s.app.sessions.show_report && s.app.page == Page::Results);
        rematch(&mut s, &seed, &initial_machines);
        Some(result)
    } else {
        s.key(Key::Escape, false);
        s.page(Page::Pause);
        s.click("pause-home");
        s.click("confirm-leave");
        None
    };
    s.page(Page::Home);
    s.click(("row", 5usize));
    s.wait("record", |c| c.page == Page::Replays && !c.library.is_empty());
    assert_eq!(s.app.library[0].seed, seed);
    if let Some(game) = &outcome {
        let key = s
            .app
            .library
            .iter()
            .find(|r| r.seed == seed && r.ticks == game.tick && r.complete)
            .expect("missing complete match")
            .key
            .clone();
        s.click(("entry", key.as_str()));
        assert!(s.app.library.iter().any(|r| !r.complete && r.seed == seed));
    }
    s.click("start-review");
    s.page(Page::Battle);
    assert!(s.app.is_replay());
    s.wait("review", |c| c.view.as_ref().is_some_and(|v| v.tick > 0));
    if let Some(match_result) = outcome {
        s.key(Key::Escape, false);
        s.page(Page::Pause);
        s.wait("paused replay", |c| c.paused);
        s.click(("session-speed", 3usize));
        s.wait("speed replay", |c| c.rate == 8);
        s.click("resume");
        s.page(Page::Battle);
        assert_eq!(match_result, full_game(&mut s));
        assert!(!s.app.sessions.show_report);
        s.click("result-sides");
        s.wait("standings replay", |c| c.sessions.show_report && c.reel.is_none());
        s.capture("12-replay");
        s.click("main-after");
        s.page(Page::Replays);
    }
}

// A full game and its recording use the same controls. After opening play the
// unguarded base lets us exercise a natural defeat without a debug victory.
fn full_game(s: &mut Session) -> w22_protocol::state::ResultView {
    let start = Instant::now();
    let mut next = 0;
    let mut peak = 0;
    let mut frames = 0;
    let mut checked_warning = false;
    while s.app.page != Page::Results {
        s.idle();
        let v = s.app.view.as_deref().expect("match ended without a result");
        assert!(
            start.elapsed().as_secs() < 1200 && v.tick <= 60 * 3600,
            "unfinished {} {:?}",
            v.tick,
            s.app.toast
        );
        frames += 1;
        peak = peak.max(v.contacts.iter().filter(|c| c.visible).count());
        if v.tick >= next {
            eprintln!(
                "match review={} t={} hp={} visible={} frames={} elapsed={:?}",
                s.app.is_replay(),
                v.tick,
                v.center.hp,
                peak,
                frames,
                start.elapsed()
            );
            next = v.tick + 60 * 180;
        }
        if !checked_warning
            && s.app.page == Page::Battle
            && s.ctx.read_response(egui::Id::unique("attack-warning")).is_some()
        {
            checked_warning = true;
            let ids = s.app.battle.as_ref().unwrap().selection.clone();
            s.capture(if s.app.is_replay() {
                "12a-alert"
            } else {
                "10b-alert"
            });
            s.key(Key::F1, false);
            if let Some(b) = &s.app.battle {
                assert_eq!(b.selection, ids)
            }
        }
        thread::sleep(Duration::from_millis(115));
    }
    s.idle();
    let outcome = s.app.view.as_deref().unwrap().finished.clone().unwrap();
    eprintln!(
        "result {:?} peak={} frames={} elapsed={:?}",
        outcome,
        peak,
        frames,
        start.elapsed()
    );
    assert!(!outcome.incomplete);
    assert_eq!(outcome.winner, Some(1));
    assert!(peak > 0 && outcome.stats[1].built > 0 && outcome.stats[1].damage >= 1920);
    outcome
}

// Park the real collector on the exit using the configured Move hotkey,
// then reach that exit from each of the three player-facing notifications.
fn occupy_exit(s: &mut Session, id: Id) {
    s.key(Key::Num6, false);
    s.key(Key::Space, false);
    let at = s.app.view.as_deref().unwrap().shop.lanes[0].exit;
    s.key(Key::Y, false);
    let cam = &s.app.battle.as_ref().unwrap().cam;
    let pos = cam.project(at, 0);
    assert!(cam.area.contains(pos), "{pos:?} {:?}", cam.area);
    s.at(pos, PointerButton::Primary);
    s.wait("parked", |c| {
        let v = c.view.as_deref().unwrap();
        let u = v.unit(id).unwrap();
        u.idle() && u.body.at.dist(at) < 900
    });
}
fn clear_exit(s: &mut Session, id: Id) {
    s.wait("blocked gate", |c| {
        c.view.as_ref().unwrap().lines[0]
            .job
            .as_ref()
            .is_some_and(|j| j.blocked)
    });
    let v = s.app.view.as_deref().unwrap();
    let job = v.lines[0].job.as_ref().unwrap().id;
    let event = v
        .log
        .iter()
        .find(|e| e.code == "GATE" && e.object == 1)
        .unwrap()
        .id;
    s.capture("08-blocked");
    for button in 0..3 {
        s.key(Key::Num2, false);
        assert_ne!(s.app.battle.as_ref().unwrap().selection, [id]);
        match button {
            0 => s.click(("line", job)),
            1 => {
                s.click(("view", 7usize));
                s.click(("event", event));
            }
            _ => {
                s.key(Key::B, false);
                s.page(Page::Workshop);
                s.click(("worktab", 3usize));
                s.click(("show-gate", 0usize));
            }
        }
        s.page(Page::Battle);
        assert_eq!(
            s.app.battle.as_ref().unwrap().selection,
            [id],
            "gate link {button}"
        );
        assert_eq!(s.app.view.as_deref().unwrap().stats.built, 0);
    }
    s.capture("08b-selected");
    s.click(("move-clear", 0usize));
    s.wait("moving off apron", |c| {
        let v = c.view.as_ref().unwrap();
        v.unit(id).is_some_and(|u| {
            u.has(w22_protocol::state::TaskKind::Move) || u.body.at.dist(v.shop.lanes[0].exit) > 2500
        })
    });
}

// Start on the public seed with normal animation, keep the first manual
// route, and use the incoming material for an unmodified starting scout.
fn real_preset(s: &mut Session) {
    s.click(("row", 0usize));
    s.page(Page::Create);
    s.click(("match-type", 1usize));
    s.click(("capacity", 0usize));
    assert_eq!(s.app.connect.seed, "482731");
    s.click("connect");
    s.page(Page::Lobby);
    s.click("start");
    s.wait("playing", |c| {
        c.page == Page::Battle && c.scene.as_ref().is_some_and(|r| !r.busy())
    });
    let v = s.app.view.as_deref().unwrap();
    let id = v.units[0].body.id;
    let pile = v.site(2005).unwrap().at;
    let b = s.app.battle.as_ref().unwrap();
    assert_eq!(b.selection, [id]);
    assert!(b.harvest.enabled(&v.units[0]));
    let at = b.cam.project(pile, 740);
    assert!(b.cam.area.shrink(22.).contains(at));
    s.at(at, PointerButton::Secondary);
    let manual = |c: &Client| {
        c.view
            .as_ref()
            .unwrap()
            .unit(id)
            .unwrap()
            .program
            .is_some_and(|p| p.op == Op::Collect && !p.assisted && p.target == 2005)
    };
    s.wait("manual collection", manual);
    s.key(Key::G, false);
    assert!(manual(&s.app));
    assert!(
        !s.app
            .battle
            .as_ref()
            .unwrap()
            .harvest
            .enabled(s.app.view.as_ref().unwrap().unit(id).unwrap())
    );

    s.modified_key(Key::Space, Modifiers::SHIFT);
    let mid = s.app.battle.as_ref().unwrap().cam.area.center();
    s.frame(vec![Event::PointerMoved(mid)]);
    for _ in 0..4 {
        s.frame(vec![Event::Zoom(1.51)]);
    }
    assert_eq!(s.app.battle.as_ref().unwrap().cam.follow, Some(id));
    s.wait("cargo on manual route", |c| {
        c.view
            .as_ref()
            .unwrap()
            .unit(id)
            .unwrap()
            .cargo
            .iter()
            .any(|e| !e.tow)
    });
    let pickup = s.app.view.as_ref().unwrap().tick;
    let mut frames = Vec::new();
    if let Some(dir) = env::var_os("W22_JOURNEY_FRAMES") {
        let began = Instant::now();
        let mut next = pickup;
        while next < pickup + 150 {
            s.idle();
            assert!(began.elapsed() < Duration::from_secs(30));
            let tick = s.app.view.as_ref().unwrap().tick;
            if tick < next {
                continue;
            }
            let target = s.target.as_ref().unwrap();
            frames.push((
                tick,
                target.width(),
                target.height(),
                crate::scene::read_rgba(&s.app.graphics, target),
            ));
            next = tick + 12;
        }
        // Encode afterwards so a slow PNG writer cannot change the filmed motion.
        for (tick, w, h, pixels) in frames {
            let path = PathBuf::from(&dir).join(format!("grip-{tick:05}.png"));
            image::save_buffer(path, &pixels, w, h, image::ColorType::Rgba8).unwrap();
        }
    }
    assert!(manual(&s.app));
    s.key(Key::Escape, false);
    s.page(Page::Pause);
    s.wait("paused", |c| c.paused);
    s.click(("session-speed", 3usize));
    s.wait("speed", |c| c.rate == 8);
    s.click("resume");
    s.page(Page::Battle);
    // A completed trip only means that the truck has been released. The
    // pallet and the chassis may still be flying to the warehouse.
    s.wait("workshop received the cargo", |c| {
        let v = c.view.as_ref().unwrap();
        v.stats.gathered > 0 && v.reception.flights.is_empty() && v.reception.parked.is_empty()
    });
    let stock = &s.app.view.as_ref().unwrap().warehouse;
    assert!(
        w22_protocol::catalog::defaults()[0]
            .parts
            .iter()
            .all(|&part| stock.iter().any(|item| item.kind == part)),
        "{:?}",
        stock.iter().map(|x| x.kind).collect::<Vec<_>>()
    );
    s.key(Key::B, false);
    s.page(Page::Workshop);
    s.click(("project", "SCOUT"));
    s.click("alter");
    s.capture("same-preset-stock");
    s.click("build-once");
    s.wait("build same blueprint", |c| {
        c.view.as_ref().unwrap().lines.iter().any(|l| l.job.is_some())
    });
    s.click("editor-close");
    s.wait("second scout", |c| c.view.as_ref().unwrap().stats.built > 0);
    s.page(Page::Battle);
    select_twins(s);
}

// The unmodified SCOUT blueprint matches the starting XS. Bring the
// original close enough to leave the second machine outside the viewport.
fn select_twins(s: &mut Session) {
    let v = s.app.view.as_deref().unwrap();
    let first = v.units[1].body.id;
    let second = v.units[2].body.id;
    assert_eq!(v.units[1].name, v.units[2].name);
    assert_eq!(v.units[1].parts.len(), v.units[2].parts.len());
    s.key(Key::Num2, false);
    s.modified_key(Key::Space, Modifiers::SHIFT);
    let mid = s.app.battle.as_ref().unwrap().cam.area.center();
    s.frame(vec![Event::PointerMoved(mid)]);
    for _ in 0..4 {
        s.frame(vec![Event::Zoom(1.51)]);
    }
    s.wait("scout mesh", |c| c.scene.as_ref().is_some_and(|r| !r.busy()));
    let b = s.app.battle.as_ref().unwrap();
    let v = s.app.view.as_deref().unwrap();
    let scout = v.unit(first).unwrap().body;
    let other = v.unit(second).unwrap().body;
    let at = b.cam.project(scout.at, scout.lift + scout.height / 2);
    let off = b.cam.project(other.at, other.lift + other.height / 2);
    assert!(
        b.cam.area.contains(at) && !b.cam.area.contains(off),
        "{at:?} {off:?}"
    );
    s.at(at, PointerButton::Primary);
    assert_eq!(s.app.battle.as_ref().unwrap().selection, [first]);
    s.at(at, PointerButton::Primary);
    assert_eq!(s.app.battle.as_ref().unwrap().selection, [first]);
    eprintln!("Double click excluded scout {second} outside the viewport at {off:?}");
    s.capture("same-preset-near");

    s.t += 0.7;
    s.frame(vec![Event::PointerMoved(mid)]);
    for _ in 0..5 {
        s.frame(vec![Event::Zoom(0.65)]);
    }
    s.wait("both scouts", |c| c.scene.as_ref().is_some_and(|r| !r.busy()));
    let b = s.app.battle.as_ref().unwrap();
    let v = s.app.view.as_deref().unwrap();
    let center = |id| {
        let body = v.unit(id).unwrap().body;
        b.cam.project(body.at, body.lift + body.height / 2)
    };
    let (a, z) = (center(first), center(second));
    assert!(b.cam.area.contains(a) && b.cam.area.contains(z), "{a:?} {z:?}");
    s.at(a, PointerButton::Primary);
    s.at(a, PointerButton::Primary);
    assert_eq!(s.app.battle.as_ref().unwrap().selection, [first, second]);
    eprintln!("Double click selected both visible scouts {first} at {a:?} and {second} at {z:?}");
    s.capture("same-preset");
}

// Select all three machines with a box and move them using the reassigned key.
fn regroup(s: &mut Session) {
    s.key(Key::Tab, false);
    let b = s.app.battle.as_ref().unwrap();
    let v = s.app.view.as_deref().unwrap();
    let mut rect = Rect::NOTHING;
    for u in &v.units {
        rect.extend_with(b.cam.project(u.body.at, u.body.lift + u.body.height / 2));
    }
    let from = rect.min - vec2(24., 24.);
    let to = rect.max + vec2(24., 24.);
    assert!(b.cam.area.contains(from) && b.cam.area.contains(to));
    let event = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    s.frame(vec![Event::PointerMoved(from)]);
    s.frame(vec![event(from, true)]);
    s.frame(vec![Event::PointerMoved(from.lerp(to, 0.5))]);
    s.frame(vec![Event::PointerMoved(to)]);
    s.frame(vec![event(to, false)]);
    s.idle();
    let b = s.app.battle.as_ref().unwrap();
    assert_eq!(b.selection.len(), 3, "{:?}", b.selection);
    s.key(Key::Num8, true);
    s.key(Key::Num1, true);
    let saved_at = s.app.view.as_deref().unwrap().tick;
    s.wait("groups", |c| c.view.as_ref().unwrap().tick > saved_at);
    assert_eq!(s.app.battle.as_ref().unwrap().groups[1].len(), 3);
    s.key(Key::Tab, false);
    s.key(Key::Num2, false);
    s.key(Key::Num8, false);
    s.key(Key::Y, false);
    let b = s.app.battle.as_ref().unwrap();
    let at = s.app.view.as_ref().unwrap().home.at.offset(13100, -15700);
    let target = b.cam.project(at, 0);
    assert!(b.cam.area.contains(target));
    s.at(target, PointerButton::Primary);
    let b = s.app.battle.as_ref().unwrap();
    let start = s.app.view.as_ref().unwrap().tick;
    assert_eq!(b.selection.len(), 3);
    assert_eq!(b.target.unwrap().2, Op::Move);
    s.wait("regroup", |c| {
        let v = c.view.as_ref().unwrap();
        v.tick > start
            && v.units.len() == 3
            && v.units.iter().all(|u| {
                u.linked
                    && u.program.is_none()
                    && !u.has(w22_protocol::state::TaskKind::Move)
                    && u.body.at.dist(at) < 9000
            })
    });
    let group = &s.app.view.as_deref().unwrap().units;
    for (i, u) in group.iter().enumerate() {
        assert!(
            group[..i]
                .iter()
                .all(|m| u.body.at.dist(m.body.at) > u.body.radius + m.body.radius)
        );
    }
}

// Report input release to completed off-screen frame, including rendering
// the terrain, models and HUD. Display scan-out and network travel are separate.
fn measure_input(s: &mut Session, count: usize) {
    s.key(Key::Num2, false);
    let id = s.app.battle.as_ref().unwrap().selection[0];
    let actor = |c: &Client| c.view.as_ref().unwrap().unit(id).unwrap().body;
    let origin = actor(&s.app).at;
    let mut markers = vec![];
    let mut responses = vec![];
    for i in 0..count {
        let steady = Instant::now();
        while steady.elapsed() < Duration::from_millis(154 + 37 * i as u64 % 100) {
            s.idle();
        }
        let start = actor(&s.app);
        let point = origin.offset(if i % 2 == 0 { 8900 } else { -8900 }, 6200);
        let cam = &s.app.battle.as_ref().unwrap().cam;
        let pos = cam.project(point, 0);
        assert!(cam.area.contains(pos));
        let before = cam.project(start.at, start.lift);
        s.key(Key::Y, false);
        assert_eq!(s.app.battle.as_ref().unwrap().mode, Some(Op::Move));
        s.frame(vec![Event::PointerMoved(pos)]);
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        s.frame(vec![button(true)]);
        let click = Instant::now();
        s.frame(vec![button(false)]);
        assert!(
            s.app
                .battle
                .as_ref()
                .unwrap()
                .target
                .is_some_and(|(_, time, op)| time >= click && op == Op::Move)
        );
        markers.push(click.elapsed().as_micros());
        loop {
            s.idle();
            let c = &s.app;
            // Conservative lower bound for interpolation at this frame.
            let scene = c
                .timeline
                .sample(c.view.as_ref().unwrap(), c.previous.as_deref(), s.frame_start);
            let b = scene.actor(id).unwrap().body;
            let at = c.battle.as_ref().unwrap().cam.project(b.at, b.lift);
            if at.distance(before) >= 1.0 {
                responses.push(click.elapsed().as_micros());
                break;
            }
            assert!(
                click.elapsed().as_secs() < 8,
                "motion timeout {:?} {:?}",
                c.page,
                c.toast
            );
        }
        s.key(Key::X, false);
        s.wait("halt", |c| {
            c.view.as_ref().unwrap().unit(id).unwrap().queue.is_empty()
        });
    }
    for (name, mut values) in [("marker", markers), ("motion", responses)] {
        values.sort_unstable();
        eprintln!(
            "{name} microseconds {} observations median={} p95={} all={values:?}",
            count,
            values[count / 2],
            values[(count * 95).div_ceil(100) - 1]
        );
    }
}

// Synthetic stress of the client queue using copies of an observed scout.
// These orders never leave the test. The actual match uses only input events.
fn dispatch_checks(observation: &View) {
    let mut v = observation.clone();
    let scout = v.units.iter().find(|u| u.body.air).unwrap().clone();
    v.units = (0..420)
        .map(|i| {
            let mut unit = scout.clone();
            unit.body.id = 10_000 + i;
            unit
        })
        .collect();
    let ids: Vec<_> = v.units.iter().map(|u| u.body.id).collect();
    let at = v.home.at.offset(28100, -24000);
    let issue = || Order::new(Op::Move).group(ids.clone()).at(at);
    let mut b = battle::Battle::new(&v);
    assert_eq!(b.groups[2].len(), 420);
    let (mut ready, lost) = b.schedule(&v, issue()).unwrap();
    assert_eq!(lost, 0);
    assert_eq!(ready.len(), 24);
    assert!(b.release(&v, None).is_empty());
    b.set_group(2, vec![ids[0]]);
    for _ in 0..18 {
        v.tick += 6;
        let batch = b.release(&v, None);
        assert!(batch.len() <= 24);
        ready.extend(batch);
    }
    assert_eq!(b.groups[2], [ids[0]]);
    assert_eq!(ready.len(), ids.len());
    let mut slots = std::collections::BTreeSet::new();
    let mut moved = std::collections::BTreeSet::new();
    for cmd in ready {
        assert!(cmd.check().is_ok());
        assert_eq!(cmd.units.len(), 1);
        assert!(moved.insert(cmd.units[0]));
        let p = cmd.point().unwrap();
        assert!(slots.insert((p.x, p.y)));
    }
    let cut = ids[1];
    v.units[1].linked = false;
    let (first, lost) = b.schedule(&v, issue()).unwrap();
    assert_eq!(lost, 1);
    assert!(first.iter().all(|c| !c.units.contains(&cut)));
    let (stopped, lost) = b.schedule(&v, Order::new(Op::Stop).group(ids.clone())).unwrap();
    assert_eq!(lost, 1);
    assert_eq!(stopped.len(), 1);
    assert_eq!(stopped[0].units.len(), 419);
    v.tick += 6;
    assert!(b.release(&v, None).is_empty());
    v.units[1].linked = true;
    v.tick += 6;
    let tail = b.release(&v, None);
    assert_eq!(tail.len(), 1);
    assert_eq!(tail[0].op, Op::Stop);
    assert_eq!(tail[0].units, [cut]);
    v.units.remove(0);
    v.tick += 6;
    assert!(b.release(&v, None).is_empty());
    assert!(b.groups[2].is_empty());
}

// From the assembly bench, send the missing *kinds* to the selected
// collector, switch projects in the filter and clear it before collecting.
fn source_parts(s: &mut Session, id: Id) {
    let select = |s: &Session, i: usize| {
        let v = s.app.view.as_deref().unwrap();
        let bp = &s.app.profile.projects[i];
        let kinds = stock::Available::from(&v.warehouse).kinds(&bp.parts);
        assert!(!kinds.is_empty());
        kinds
    };
    let scout = select(s, 0);
    let worker = select(s, 1);
    assert_ne!(scout, worker);
    s.capture("01-start");
    s.key(Key::B, false);
    s.page(Page::Workshop);
    s.click(("project", "SCOUT"));
    s.wait("scout preview", |c| c.scene.as_ref().is_some_and(|r| !r.busy()));
    s.click("track-stock");
    assert!(s.app.battle.as_ref().unwrap().tracking());
    s.capture("02-missing");
    s.click("source-parts");
    s.page(Page::Battle);
    s.capture("03-filter");
    s.click("filter-apply");
    let filter = |c: &Client| c.view.as_deref().unwrap().unit(id).unwrap().filter.clone();
    s.wait("scout filter", |c| filter(c) == scout);
    s.key(Key::F, false);
    s.click("filter-presets");
    s.key(Key::Escape, false);
    s.click("filter-presets");
    s.capture("04-shortages");
    s.click(("supply-preset", 1usize));
    s.click("filter-cancel");
    assert_eq!(filter(&s.app), scout);
    s.key(Key::F, false);
    s.click("filter-presets");
    s.click(("supply-preset", 1usize));
    s.click("filter-apply");
    s.wait("worker filter", |c| filter(c) == worker);
    s.capture("05-located");
    // Open a sighting without changing the collector selection. Restore
    // the view around the collector before the first order.
    let before = s.app.battle.as_ref().unwrap().cam.at;
    let known = (0..3).find(|&n| {
        let project = &s.app.profile.projects[0];
        let obs = s.app.view.as_deref().unwrap();
        let wanted = stock::Available::from(&obs.warehouse).kinds(&project.parts);
        wanted.get(n).is_some_and(|&part| {
            obs.piles.iter().any(|pile| {
                !pile.empty
                    && pile
                        .top
                        .iter()
                        .chain(&pile.items)
                        .any(|k| k.kind == part && k.acceptable())
            })
        })
    });
    if let Some(n) = known {
        s.click(("tracking-part", n));
        s.capture("05b-sighting");
        let b = s.app.battle.as_ref().unwrap();
        assert_eq!(b.selection, [id]);
        assert_ne!(b.cam.at, before);
    }
    s.key(Key::F2, false);
    assert!(!s.app.battle.as_ref().unwrap().tracking());
    s.key(Key::F, false);
    s.click("filter-any");
    s.click("filter-apply");
    s.wait("unrestricted", |c| filter(c).is_empty());
    assert_eq!(s.app.view.as_ref().unwrap().jobs().count(), 0);
}

// A rematch must go through the lobby. A short, aborted rematch must not
// overwrite the completed game, even when both games use the same seed.
// Choose a clearing with room to rotate the whole group. Restrict the
// choice to visible obstacles just as the player would.
fn assembly_point(s: &Session) -> (Pos2, Pos2) {
    let v = s.app.view.as_deref().unwrap();
    let cam = &s.app.battle.as_ref().unwrap().cam;
    let base = v.home.at;
    for (x, y) in [
        (18600, -19400),
        (13100, -15700),
        (20300, -26700),
        (27400, -18600),
        (9400, -27400),
        (33600, -28500),
    ] {
        let at = base.offset(x, y);
        let from = cam.project(at, 0);
        let to = from + vec2(71., -42.);
        let valid = cam.area.shrink(36.);
        if valid.contains(from)
            && valid.contains(to)
            && at.valid()
            && !v.shop.yard.contains(at, 9600)
            && v.center.at.dist(at) > v.center.radius + 9600
            && !w22_companion::formation::obstacles(v, &cam.map).any(|b| b.contains(at, 9600))
        {
            return (from, to);
        }
    }
    // The automatic layout still checks each requested position separately.
    let from = cam.project(base.offset(13100, -15700), 0);
    (from, from + vec2(0., -50.))
}

fn position_squad(s: &mut Session) {
    // A rematch starts a new automatic trip. Shift+N must skip the busy collector
    // until the player turns off collection and the pending order has cleared.
    let units = &s.app.view.as_deref().unwrap().units;
    let (collector, scout) = (units[0].body.id, units[1].body.id);
    s.wait("automatic trip after rematch", |c| {
        let u = c.view.as_deref().unwrap().unit(collector).unwrap();
        c.battle.as_ref().unwrap().harvest.enabled(u) && u.program.is_some_and(|p| p.op == Op::Collect)
    });
    s.modified_key(Key::N, Modifiers::SHIFT);
    assert_eq!(s.app.battle.as_ref().unwrap().selection, [scout]);
    s.key(Key::Num1, false);
    assert_eq!(s.app.battle.as_ref().unwrap().selection, [collector]);
    s.click(("act", 6usize));
    s.wait("both machines available for formation", |c| {
        let v = c.view.as_deref().unwrap();
        !c.battle
            .as_ref()
            .unwrap()
            .harvest
            .enabled(v.unit(collector).unwrap())
            && v.units.iter().all(|u| u.idle())
    });
    s.key(Key::N, false);
    assert_eq!(s.app.battle.as_ref().unwrap().selection.len(), 1);
    s.modified_key(Key::N, Modifiers::SHIFT);
    assert_eq!(s.app.battle.as_ref().unwrap().selection, [collector, scout]);
    s.key(Key::Z, false);
    s.click(("formation", 1usize));
    s.click("march-wait");
    s.key(Key::Escape, false);
    let (from, to) = assembly_point(s);
    let event = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    s.frame(vec![Event::PointerMoved(from)]);
    s.frame(vec![event(from, true)]);
    s.frame(vec![Event::PointerMoved(from.lerp(to, 0.5))]);
    s.frame(vec![Event::PointerMoved(to)]);
    assert_eq!(s.app.battle.as_ref().unwrap().mode, Some(Op::Formation));
    s.capture("13-facing");
    s.frame(vec![event(to, false)]);
    s.idle();
    let b = s.app.battle.as_ref().unwrap();
    assert!(b.mode.is_none(), "{:?}", s.app.toast);
    assert_eq!(b.target.map(|t| t.2), Some(Op::Move), "{:?}", s.app.toast);
    let anchor = b.cam.pick(from);
    s.wait("formation", |c| {
        let v = c.view.as_ref().unwrap();
        v.units.iter().all(|u| u.body.at.dist(anchor) < 6000 && u.idle())
            && v.units[0].body.at.dist(v.units[1].body.at) > 4000
    });
    s.capture("14-in-line");
}

fn rematch(s: &mut Session, seed: &str, initial: &[w22_protocol::state::Body]) {
    s.click("rematch");
    s.page(Page::Lobby);
    let room = s.app.room.as_ref().unwrap();
    assert_eq!(room.seed, seed);
    assert_eq!(room.members.len(), 2);
    s.click("start");
    s.page(Page::Battle);
    s.wait("restarted", |c| c.view.as_ref().is_some_and(|v| v.tick > 0));
    let v = s.app.view.as_deref().unwrap();
    assert_eq!(v.seed, seed);
    assert_eq!(v.units.len(), 2);
    assert_eq!(v.lines.len(), 1);
    assert_eq!(v.center.hp, v.center.max_hp);
    let spawn = &s.app.battle.as_ref().unwrap().spawn;
    assert_eq!(spawn.len(), initial.len());
    for (u, b) in spawn.iter().zip(initial) {
        assert_eq!((u.id, u.at, u.hull), (b.id, b.at, b.hull));
    }
    for u in &v.units {
        assert!(u.filter.is_empty());
    }
    assert!(s.app.battle.as_ref().unwrap().groups[8].is_empty());
    assert_eq!(s.app.rate, 1);
    assert!(v.warehouse.is_empty() && v.jobs().next().is_none() && v.stats.built == 0);
    position_squad(s);
    s.key(Key::Escape, false);
    s.page(Page::Pause);
    s.click("pause-home");
    s.click("confirm-leave");
}

// Fly in a second collection run, build an armed S on the same line and
// escort the original tracked vehicle. All waypoints and targets come
// from this player's view, including the two discovered pile labels.
fn protect_supply(s: &mut Session, id: Id) {
    fn collect(s: &mut Session, label: &str) {
        s.key(Key::Num6, false);
        s.key(Key::Space, false);
        let v = s.app.view.as_deref().unwrap();
        let heap = v.piles.iter().find(|p| p.label == label && !p.empty).unwrap();
        let at = heap.at;
        let target = heap.id;
        let cam = &s.app.battle.as_ref().unwrap().cam;
        let center = cam.area.center();
        let delta = center - cam.project(at, 0);
        let from = center - delta * 0.43;
        let to = center + delta * 0.43;
        assert!(cam.area.contains(from) && cam.area.contains(to));
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Middle,
            pressed,
            modifiers: Modifiers::NONE,
        };
        s.frame(vec![Event::PointerMoved(from)]);
        s.frame(vec![button(from, true)]);
        s.frame(vec![Event::PointerMoved(center)]);
        s.frame(vec![Event::PointerMoved(to)]);
        s.frame(vec![button(to, false)]);
        s.idle();
        let cam = &s.app.battle.as_ref().unwrap().cam;
        let pixel = cam.project(at, 740);
        assert!(cam.area.shrink(8.).contains(pixel), "{label} {pixel:?}");
        s.at(pixel, PointerButton::Secondary);
        assert_eq!(s.app.battle.as_ref().unwrap().target.unwrap().2, Op::Collect);
        s.wait("ordered pickup", |c| {
            c.view.as_ref().unwrap().units.iter().any(|u| {
                u.program
                    .is_some_and(|p| p.op == Op::Collect && p.target == target)
            })
        });
    }
    collect(s, "Лёгкое вооружение");
    s.wait("armament", |c| {
        c.view
            .as_ref()
            .unwrap()
            .warehouse
            .iter()
            .any(|k| k.kind == Part::GunLight && k.acceptable())
    });
    s.key(Key::X, false);
    // Stop explicitly holds position. An idle observation can instead be
    // the brief gap between unloading and applying the next input.
    s.wait("collector stopped", |c| {
        let u = c.view.as_ref().unwrap().unit(id).unwrap();
        u.held && u.queue.is_empty() && u.program.is_none() && !u.auto_fire && u.guard == 0
    });
    s.key(Key::B, false);
    s.page(Page::Workshop);
    s.click(("worktab", 0usize));
    s.click(("project", "LIGHT"));
    s.wait("fighter preview", |c| c.scene.as_ref().is_some_and(|r| !r.busy()));
    s.capture("20-fighter");
    s.click("build-once");
    s.wait("fighter build", |c| {
        c.view.as_ref().unwrap().lines[0].job.is_some()
    });
    s.click("editor-close");
    s.page(Page::Battle);
    s.wait("fighter exit", |c| {
        c.view
            .as_ref()
            .unwrap()
            .units
            .iter()
            .any(|u| u.body.weapon.is_some() && u.body.travel > 9000)
    });
    s.key(Key::Num6, false);
    s.key(Key::Space, false);
    s.key(Key::Num3, false);
    let b = s.app.battle.as_ref().unwrap();
    let v = s.app.view.as_ref().unwrap();
    let fighter = v.units.iter().find(|u| u.body.weapon.is_some()).unwrap().body.id;
    battle::check_supply_selection(v, fighter);
    assert_eq!(b.selection, [fighter]);
    let worker = v.unit(id).unwrap().body;
    let aim = b.cam.project(worker.at, worker.lift + worker.height / 2);
    s.at(aim, PointerButton::Secondary);
    assert_eq!(s.app.battle.as_ref().unwrap().target.unwrap().2, Op::Guard);
    s.wait("guard confirmed", |c| {
        c.view
            .as_ref()
            .unwrap()
            .unit(fighter)
            .is_some_and(|u| u.guard == id && u.auto_fire && u.rounds() > 0)
    });
    let current = s.app.view.as_deref().unwrap();
    battle::check_links(current, current.unit(fighter).unwrap());
    s.click(("guard-focus", fighter, id));
    let now = s.app.view.as_deref().unwrap();
    let b = s.app.battle.as_ref().unwrap();
    assert_eq!(b.selection, [fighter]);
    assert_eq!(b.cam.at, now.unit(id).unwrap().body.at);
    assert_eq!(now.unit(fighter).unwrap().guard, id);
    let before = s.app.view.as_ref().unwrap().unit(fighter).unwrap().body.travel;
    collect(s, "Ангар");
    s.key(Key::Num3, false);
    s.wait("escort following", |c| {
        let v = c.view.as_ref().unwrap();
        v.unit(fighter)
            .is_some_and(|u| u.guard == id && u.body.travel > before + 12000)
            && v.unit(id)
                .is_some_and(|u| u.program.is_some_and(|p| p.op == Op::Collect))
    });
    s.key(Key::Space, false);
    s.capture("21-guard");
    s.click(("view", 5usize));
    let area = s.app.battle.as_ref().unwrap().cam.area;
    s.frame(vec![Event::PointerMoved(area.center() + area.size() * 0.22)]);
    s.capture("21b-ranges");
    s.click(("view", 5usize));
    let prior = s.app.view.as_ref().unwrap().stats.cycles;
    s.wait("escort return", |c| c.view.as_ref().unwrap().stats.cycles > prior);
    let v = s.app.view.as_deref().unwrap();
    assert_eq!(v.unit(fighter).unwrap().guard, id);
    eprintln!(
        "Escort followed through delivery at {} ticks: {:?}",
        v.tick, v.stats
    );
}

// This branch is explicitly opted into after a release is public. A normal
// controls run never contacts the release channel. All actions use buttons.
fn channel(s: &mut Session, digest: String) {
    use w22_protocol::release::file_hash;
    assert!(digest.len() == 64 && digest.bytes().all(|c| c.is_ascii_hexdigit()));
    let file = user::data()
        .unwrap()
        .join("Updates")
        .join(format!("{digest}.zip"));
    let part = file.with_extension("part");
    let index = file.with_file_name("accepted.json");
    let pending = file.with_file_name("pending.json");
    let ctx = s.ctx.clone();
    let clickable = |id: &str| {
        ctx.read_response(egui::Id::unique(id))
            .is_some_and(|r| r.sense.senses_click())
    };
    // A click begins work after the controls have been painted. The response
    // for that frame can still describe the previously enabled button.
    let idle = |c: &Client| c.updates.settled() && clickable("query");
    s.click("patch");
    s.page(Page::Updates);
    s.wait("local catalog", idle);
    assert!(!index.exists() && !file.exists() && !part.exists());
    s.capture("30-manual");
    s.click("query");
    s.wait("check signed release", idle);
    s.capture("31-checked");
    let meta = fs::read_to_string(&index).expect("No validated catalog after pressing Check");
    assert!(meta.contains(&digest) && !file.exists() && !part.exists());
    assert!(!pending.exists());
    if s.app.online {
        assert!(
            !clickable("download-release"),
            "Already running the official version"
        );
        return;
    }
    // A local development build can retrieve the approved edition at the
    // same version. Interrupt the transfer, reopen the page and resume.
    assert!(clickable("download-release"));
    s.click("download-release");
    s.wait("begin transfer", |c| {
        fs::metadata(&part).is_ok_and(|f| f.len() >= 1024 * 1024) || file.exists() || idle(c)
    });
    if !file.exists() {
        s.click("cancel-update");
        s.wait("cancelled", idle);
        let prefix = fs::metadata(&part).unwrap().len();
        assert!(prefix > 0 && prefix % (1024 * 1024) == 0);
        s.key(Key::Escape, false);
        s.page(Page::Home);
        s.click("patch");
        s.page(Page::Updates);
        s.wait("resume offered", |c| idle(c) && clickable("download-release"));
        s.capture("32-resume");
        assert_eq!(fs::metadata(&part).unwrap().len(), prefix);
        assert_eq!(fs::read_to_string(&index).unwrap(), meta);
        s.click("download-release");
        eprintln!("Resuming after {prefix} verified bytes");
    }
    let started = Instant::now();
    while !idle(&s.app) {
        assert!(started.elapsed() < Duration::from_secs(1800));
        thread::sleep(Duration::from_millis(150));
        s.idle();
    }
    s.capture("33-ready");
    assert!(clickable("install-release") && !pending.exists() && !part.exists());
    assert_eq!(file_hash(&file).unwrap(), digest);
}

// Screen fixtures only. Drop the local session before supplying display
// messages. No sockets, game commands, votes or changes to world data.
fn notice_views(s: &mut Session) {
    assert!(s.app.request(Request::Local {
        name: "Север".into(),
        seed: "482731".into(),
        count: 4
    }));
    s.page(Page::Lobby);
    s.click("start");
    s.page(Page::Battle);
    s.wait("terrain", |c| c.scene.as_ref().is_some_and(|r| !r.busy()));
    drop(s.app.bridge.take());
    let mut room = s.app.room.clone().unwrap();
    room.mode = Mode::Join;
    room.checked = false;
    for (i, u) in room.members.iter_mut().enumerate() {
        u.name = ["Север", "Запад", "Юг", "Восток"][i].into();
        u.ms = [None, Some(38), Some(21), Some(43)][i];
    }
    s.app.incoming(Response::Room { room: room.clone() });
    s.click("network-status");
    s.page(Page::MatchNetwork);
    s.key(Key::Escape, false);
    s.page(Page::Battle);
    let status = |waiting: Vec<usize>| Response::State {
        paused: !waiting.is_empty(),
        waiting,
        rate: 1,
    };
    s.app.incoming(status(vec![1]));
    s.capture("40-waiting");
    s.click("link-info");
    s.page(Page::MatchNetwork);
    s.capture("41-network");
    s.app.incoming(Response::Room { room });
    assert_eq!(s.app.page, Page::MatchNetwork);
    s.click("link-back");
    s.page(Page::Battle);
    s.app.incoming(status(vec![]));
    assert!(!s.app.link.is_waiting());
    for (code, side) in [
        ("INVALID_PACKET", Some(3)),
        ("DRIFT", None),
        ("COMBAT_DRIFT", Some(1)),
    ] {
        s.app.incoming(Response::Alert {
            code: code.into(),
            side,
        });
    }
    s.capture("42-warning");
    s.click("link-info");
    s.page(Page::MatchNetwork);
    s.capture("43-details");
    s.area = Rect::from_min_size(Pos2::ZERO, vec2(960., 600.));
    s.capture("44-small");
    s.click("link-save");
    let file = fs::read_dir(user::data().unwrap().join("Reports"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let report = fs::read_to_string(file).unwrap();
    assert!(report.contains("Красный") && report.contains("расчёт боя"));
    for secret in ["Север", "Запад", "Юг", "Восток", "Жёлтый", "127.0.0.1"] {
        assert!(!report.contains(secret), "{secret}")
    }
    s.click("link-back");
    s.page(Page::Battle);
    s.key(Key::Escape, false);
    s.page(Page::Pause);
    s.click("pause-network");
    s.page(Page::MatchNetwork);
    s.key(Key::Escape, false);
    s.page(Page::Pause);
    s.app.incoming(Response::Home {
        version: w22_protocol::VERSION.to_string(),
        available: s.app.online,
        reason: None,
    });
    assert!(!s.app.link.warned());
}

// Select a real industrial pile, follow the return and read the receipts
// without spawning cargo or injecting a prepared game state.
fn hauling(s: &mut Session) {
    s.area = Rect::from_min_size(Pos2::ZERO, vec2(1600., 900.));
    s.click(("row", 0usize));
    s.page(Page::Create);
    s.click(("match-type", 1usize));
    s.click(("capacity", 0usize));
    assert_eq!(s.app.connect.seed, "482731");
    s.click("connect");
    s.page(Page::Lobby);
    s.click("start");
    s.page(Page::Battle);
    s.wait("terrain", |c| c.scene.as_ref().is_some_and(|r| !r.busy()));
    let v = s.app.view.as_deref().unwrap();
    let unit = v
        .units
        .iter()
        .find(|u| u.component(Part::Manipulator))
        .unwrap()
        .body;
    let pile = v
        .piles
        .iter()
        .find(|p| p.label == "Промышленная № 10")
        .unwrap()
        .at;
    let id = unit.id;
    let center = s
        .app
        .battle
        .as_ref()
        .unwrap()
        .cam
        .project(unit.at, unit.height / 2);
    s.at(center, PointerButton::Primary);
    s.key(Key::Space, false);
    s.capture("50-yard");
    let mini = s
        .ctx
        .read_response(egui::Id::unique("mini"))
        .unwrap()
        .interact_rect;
    let mark = crate::scene::camera::mini(mini, pile);
    let span = s.app.battle.as_ref().unwrap().cam.span;
    s.frame(vec![Event::PointerMoved(mark)]);
    s.frame(vec![Event::Zoom(4.)]);
    s.capture("50-mini-map");
    assert_eq!(s.app.battle.as_ref().unwrap().cam.span, span);
    s.at(mark, PointerButton::Secondary);
    s.frame(vec![Event::PointerMoved(s.area.center())]);
    assert_eq!(s.app.battle.as_ref().unwrap().target.unwrap().2, Op::Collect);
    s.wait("outbound", |c| {
        c.view
            .as_ref()
            .unwrap()
            .unit(id)
            .unwrap()
            .program
            .is_some_and(|p| p.op == Op::Collect)
    });
    s.modified_key(Key::Space, Modifiers::SHIFT);
    assert_eq!(s.app.battle.as_ref().unwrap().cam.follow, Some(id));
    let rate = |s: &mut Session, i: usize| {
        s.key(Key::Escape, false);
        s.page(Page::Pause);
        s.wait("paused", |c| c.paused);
        s.click(("session-speed", i));
        s.wait("speed", |c| c.rate == 1 << i);
        s.click("resume");
        s.page(Page::Battle);
    };
    rate(s, 3);
    s.wait("train", |c| {
        c.view.as_ref().unwrap().unit(id).unwrap().train().count() >= 3
    });
    assert_eq!(s.app.battle.as_ref().unwrap().cam.follow, Some(id));
    s.capture("51-turn");
    s.wait("inbound", |c| {
        let v = c.view.as_ref().unwrap();
        let body = v.unit(id).unwrap().body;
        body.at.dist(v.shop.receiving()) < 22300
    });
    rate(s, 0);
    s.capture("52-approach");
    s.wait("reception", |c| {
        let v = c.view.as_ref().unwrap();
        !v.reception.parked.is_empty() && v.reception.flights.iter().any(|f| f.owner.source == id)
    });
    let visit = s.app.view.as_deref().unwrap();
    assert_eq!(visit.reception.parked.len(), 3);
    assert_eq!(visit.reception.flights.len(), 2);
    assert!(visit.unit(id).unwrap().train().next().is_none());
    s.capture("53-ground");
    s.wait("tray airborne", |c| {
        let v = c.view.as_ref().unwrap();
        let u = v.unit(id).unwrap();
        u.cargo.is_empty() && v.reception.flights.iter().any(|f| f.items.len() == 31)
    });
    s.capture("54-tray");
    s.wait("all received", |c| {
        let v = c.view.as_ref().unwrap();
        v.reception.parked.is_empty() && v.reception.flights.is_empty() && v.warehouse.len() == 34
    });
    let v = s.app.view.as_deref().unwrap();
    assert_eq!(v.unit(id).unwrap().trips, 1);
    assert_eq!(v.stats.gathered, 34);
    assert_eq!(
        v.log
            .iter()
            .filter(|e| e.code == "DELIVERED" && e.object == id)
            .count(),
        4
    );
    s.capture("55-received");
    s.key(Key::Space, false);
    assert!(s.app.battle.as_ref().unwrap().cam.follow.is_none());
    s.key(Key::Escape, false);
    s.page(Page::Pause);
    s.click("pause-home");
    s.click("confirm-leave");
    s.page(Page::Home);
}
