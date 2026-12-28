mod frames;
mod pointer;
#[cfg(test)]
pub(crate) use pointer::tests::MacMouse;

use crate::ui::{Client, skin};
use anyhow::{Context as _, Result};
use egui::{Context, ViewportId};
use egui_wgpu::{RendererOptions, WgpuConfiguration, WgpuSetup, winit::Painter};
use std::{
    num::NonZeroU32,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{DeviceEvent, DeviceId, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Fullscreen, Icon, Window, WindowId},
};

fn app_icon() -> Option<Icon> {
    let img = image::load_from_memory(include_bytes!("../../assets/menu/mark.png"))
        .ok()?
        .thumbnail(128, 128)
        .into_rgba8();
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).ok()
}
// The playthrough uses the same adapter selection, memory preferences and
// timer features as the desktop window, including on hybrid systems.
pub(crate) fn graphics_config(mut setup: WgpuSetup) -> WgpuConfiguration {
    if let WgpuSetup::CreateNew(new) = &mut setup {
        #[cfg(target_os = "macos")]
        {
            new.instance_descriptor.backends = wgpu::Backends::METAL;
        }
        #[cfg(windows)]
        {
            // Keep native hardware available even if a launcher requests Vulkan.
            new.instance_descriptor.backends |= wgpu::Backends::DX12;
            new.native_adapter_selector = Some(Arc::new(|adapters, surface| {
                adapters
                    .iter()
                    .filter(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
                    .filter_map(|adapter| {
                        let info = adapter.get_info();
                        // GeForce GT 1030 on Windows (555.85) can lose entire
                        // tiles on Vulkan with either 24- or 32-bit depth.
                        if (info.backend, info.vendor, info.device) == (wgpu::Backend::Vulkan, 0x10de, 0x1d01)
                        {
                            return None;
                        }
                        let class = match info.device_type {
                            wgpu::DeviceType::DiscreteGpu => 4,
                            wgpu::DeviceType::IntegratedGpu => 3,
                            wgpu::DeviceType::VirtualGpu => 2,
                            wgpu::DeviceType::Other => 1,
                            _ => 0,
                        };
                        Some(((class, info.backend == wgpu::Backend::Dx12), adapter))
                    })
                    .max_by_key(|(score, _)| *score)
                    .map(|(_, adapter)| adapter.clone())
                    .ok_or_else(|| "Нет подходящего графического устройства".to_owned())
            }));
        }
        let descriptor = new.device_descriptor.clone();
        new.device_descriptor = Arc::new(move |adapter| {
            let mut device = descriptor(adapter);
            device.memory_hints = wgpu::MemoryHints::MemoryUsage;
            device.required_features |= adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
            device
        });
    }
    WgpuConfiguration {
        wgpu_setup: setup,
        ..Default::default()
    }
}

struct Desktop {
    window: Arc<Window>,
    ctx: Context,
    state: egui_winit::State,
    pointer: pointer::Pointer,
    painter: Painter,
    frames: frames::Frames,
    client: Client,
    rendered: u64,
    deadline: Instant,
    capture: Option<PathBuf>,
    saving: Option<crossbeam_channel::Receiver<bool>>,
    started: Instant,
    previous_frame: Instant,
    refresh_display: Instant,
    occluded: bool,
    smoke: bool,
}
impl Desktop {
    fn new(event: &ActiveEventLoop, smoke: bool) -> Result<Self> {
        let capture = if cfg!(debug_assertions) {
            std::env::var_os("W22_TEST_CAPTURE").map(PathBuf::from)
        } else {
            None
        };
        let hidden = smoke || capture.is_some();
        let size = if hidden {
            let dim = |key: &str, n: u32| {
                std::env::var(key)
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(n)
                    .clamp(480, 4096)
            };
            LogicalSize::new(
                dim("W22_TEST_WIDTH", 1600) as f64,
                dim("W22_TEST_HEIGHT", 900) as f64,
            )
        } else {
            LogicalSize::new(1360., 790.)
        };
        let attrs = Window::default_attributes()
            .with_window_icon(app_icon())
            .with_title(format!(
                "W22NDC   ·   Stand-alone   {}",
                w22_protocol::CLIENT_VERSION
            ))
            .with_inner_size(size)
            .with_min_inner_size(LogicalSize::new(960., 600.))
            .with_active(!hidden)
            .with_visible(false);
        #[cfg(target_os = "macos")]
        let attrs = {
            use winit::platform::macos::WindowAttributesExtMacOS;
            attrs.with_borderless_game(true)
        };
        let window = Arc::new(event.create_window(attrs)?);
        let ctx = Context::default();
        skin::setup(&ctx);
        let config = graphics_config(WgpuSetup::from_display_handle(event.owned_display_handle()));
        let mut painter = pollster::block_on(Painter::new(
            ctx.clone(),
            config,
            false,
            RendererOptions::default(),
        ));
        pollster::block_on(painter.set_window(ViewportId::ROOT, Some(window.clone())))?;
        let graphics = painter
            .render_state()
            .context("Графическое устройство недоступно")?;
        if cfg!(debug_assertions) {
            graphics
                .device
                .on_uncaptured_error(Arc::new(|err| eprintln!("GPU: {err}")));
            graphics
                .device
                .set_device_lost_callback(|reason, message| eprintln!("Device {reason:?}: {message}"));
        }
        let max_side = graphics.device.limits().max_texture_dimension_2d as usize;
        let ui = egui_winit::State::new(
            ctx.clone(),
            ViewportId::ROOT,
            &*window,
            Some(window.scale_factor() as f32),
            window.theme(),
            Some(max_side),
        );
        let frames = frames::Frames::new(&graphics);
        let client = Client::new(&ctx, graphics, !hidden)?;
        if !hidden {
            if client.profile.fullscreen {
                window.set_fullscreen(Some(Fullscreen::Borderless(None)))
            } else if window
                .current_monitor()
                .is_some_and(|m| m.size().height < window.inner_size().height + 130)
            {
                window.set_maximized(true)
            }
            window.set_visible(true)
        }
        Ok(Self {
            window,
            ctx,
            state: ui,
            pointer: pointer::Pointer::default(),
            painter,
            frames,
            client,
            rendered: 0,
            deadline: Instant::now(),
            capture,
            saving: None,
            started: Instant::now(),
            previous_frame: Instant::now(),
            refresh_display: Instant::now(),
            occluded: false,
            smoke,
        })
    }

    fn draw(&mut self, event: &ActiveEventLoop) -> Result<()> {
        let now = Instant::now();
        let size = self.window.inner_size();
        let minimized =
            size.width == 0 || size.height == 0 || self.occluded || self.window.is_minimized() == Some(true);
        let testing = self.smoke || self.capture.is_some();
        if minimized && !testing {
            self.pointer.reset(self.window.as_ref());
            self.client.minimized();
            if self.client.quit {
                event.exit();
            }
            self.deadline = now + Duration::from_millis(125);
            return Ok(());
        }
        if testing {
            anyhow::ensure!(
                self.started.elapsed() < Duration::from_secs(60),
                "Test render timeout"
            )
        }
        if !self.frames.ready() {
            // Keep window events and the current input batch intact. Never
            // sleep on a GPU fence or queue another copy of a stale scene.
            self.deadline = now + Duration::from_millis(2);
            return Ok(());
        }
        if now >= self.refresh_display {
            self.client.display_millihertz = self
                .window
                .current_monitor()
                .and_then(|monitor| monitor.refresh_rate_millihertz());
            self.refresh_display = now + Duration::from_secs(3);
        }
        // A system fullscreen change (e.g. the Mac green button) takes
        // precedence over the stored initial window preference.
        let fullscreen = self.window.fullscreen().is_some();
        if !testing {
            self.client.observe_fullscreen(fullscreen);
        }
        let input = self.state.take_egui_input(&self.window);
        let mut result = self.ctx.run_ui(input, |ui| {
            self.client.show(ui);
            let playing = !testing && self.client.playing_field();
            self.pointer.sync(self.window.as_ref(), playing, fullscreen, size);
            if playing {
                self.pointer.paint(ui.ctx(), self.client.attack_cursor());
            }
        });
        self.state
            .handle_platform_output_with_event_loop(&self.window, event, result.platform_output);
        let scale = result.pixels_per_point;
        let primitives = self.ctx.tessellate(result.shapes, scale);
        let mut captures = vec![];
        if let Some(path) = &self.capture
            && self.saving.is_none()
            && self.rendered > 5
            && self.client.settled()
        {
            let (send, done) = crossbeam_channel::bounded(1);
            let path = path.clone();
            captures.push(egui::ScreenshotCallback::new(move |frame| {
                let mut rgba = Vec::with_capacity(frame.pixels().len() * 4);
                for c in frame.pixels() {
                    rgba.extend(c.to_srgba_unmultiplied())
                }
                let success = image::save_buffer(
                    path,
                    &rgba,
                    frame.width() as u32,
                    frame.height() as u32,
                    image::ColorType::Rgba8,
                )
                .is_ok();
                let _ = send.send(success);
            }));
            self.saving = Some(done);
        }
        let waiting = self.painter.paint_and_update_textures(
            ViewportId::ROOT,
            scale,
            [0.012, 0.036, 0.094, 1.],
            &primitives,
            &mut result.textures_delta,
            captures,
            &self.window,
        );
        self.frames.submitted();
        // Include the HUD and command submission. Presentation throttling
        // belongs to the monitor and must not count as CPU execution.
        let cpu = now
            .elapsed()
            .saturating_sub(Duration::from_secs_f32(waiting.max(0.)));
        self.client
            .frame_time(cpu, now.saturating_duration_since(self.previous_frame));
        self.previous_frame = now;
        if !testing && fullscreen != self.client.profile.fullscreen {
            self.pointer.reset(self.window.as_ref());
            self.window.set_fullscreen(
                self.client
                    .profile
                    .fullscreen
                    .then_some(Fullscreen::Borderless(None)),
            )
        }
        self.rendered += 1;
        if !testing && self.rendered >= 3 {
            self.client.presented()
        }
        if self.client.quit || self.smoke && self.rendered >= 12 && self.client.settled() {
            event.exit()
        }
        if let Some(reply) = &self.saving
            && let Ok(success) = reply.try_recv()
        {
            anyhow::ensure!(success, "Frame capture");
            event.exit()
        }
        self.deadline = next_deadline(self.deadline, now, self.client.fps());
        Ok(())
    }
}
impl Drop for Desktop {
    fn drop(&mut self) {
        self.pointer.reset(self.window.as_ref());
    }
}
// Count from the scheduled presentation, not the actual wake-up time.
// Keep a small phase correction for OS timer jitter, but never burst frames
// or spin a busy loop to catch up with a long shader load.
fn next_deadline(previous: Instant, now: Instant, fps: u16) -> Instant {
    let period = Duration::from_secs_f64(1. / fps.max(1) as f64);
    (previous.min(now) + period).max(now + period * 2 / 3)
}
#[cfg(test)]
#[test]
fn presentation_deadline_does_not_accumulate_timer_error() {
    let start = Instant::now();
    let mut due = start;
    let tick = Duration::from_secs_f64(1. / 60.);
    for i in 1..=600 {
        due = next_deadline(due, due + Duration::from_micros(1500), 60);
        assert_eq!(due, start + tick * i)
    }
    let late = due + Duration::from_secs(2);
    assert!(next_deadline(due, late, 60) > late + Duration::from_millis(10));
    assert_eq!(next_deadline(late + tick, late, 60), late + tick)
}
#[derive(Default)]
struct App {
    desktop: Option<Desktop>,
    error: Option<anyhow::Error>,
    smoke: bool,
}
impl ApplicationHandler for App {
    fn resumed(&mut self, event: &ActiveEventLoop) {
        if self.desktop.is_none() {
            match Desktop::new(event, self.smoke) {
                Ok(d) => self.desktop = Some(d),
                Err(e) => {
                    self.error = Some(e);
                    event.exit()
                }
            }
        }
    }
    fn window_event(&mut self, event: &ActiveEventLoop, id: WindowId, msg: WindowEvent) {
        let Some(d) = &mut self.desktop else { return };
        if id != d.window.id() {
            return;
        }
        if !d.pointer.input(d.window.as_ref(), &msg) {
            return;
        }
        if matches!(msg, WindowEvent::Focused(false) | WindowEvent::Occluded(true)) {
            // Invalidate both egui's hover and egui-winit's click position.
            let _ = d.state.on_window_event(
                &d.window,
                &WindowEvent::CursorLeft {
                    device_id: DeviceId::dummy(),
                },
            );
        }
        let ui = d.state.on_window_event(&d.window, &msg);
        match msg {
            WindowEvent::CloseRequested => event.exit(),
            WindowEvent::Resized(size) => {
                d.client.pause_sampling();
                if let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) {
                    d.painter.on_window_resized(ViewportId::ROOT, w, h);
                    d.deadline = Instant::now();
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = d.draw(event) {
                    self.error = Some(e);
                    event.exit()
                }
            }
            WindowEvent::Occluded(value) => {
                d.client.pause_sampling();
                d.occluded = value;
                d.deadline = Instant::now()
            }
            WindowEvent::Focused(_) | WindowEvent::ScaleFactorChanged { .. } => {
                d.client.pause_sampling();
                d.refresh_display = Instant::now();
                d.deadline = Instant::now();
            }
            WindowEvent::Moved(_) => {
                d.refresh_display = Instant::now();
            }
            _ if ui.repaint => d.deadline = d.deadline.min(Instant::now() + Duration::from_millis(10)),
            _ => {}
        }
    }
    fn device_event(&mut self, _: &ActiveEventLoop, device_id: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event
            && let Some(d) = &mut self.desktop
            && let Some(position) = d.pointer.motion(delta)
        {
            // Route the relative cursor through the normal position cache so
            // buttons, map dragging, minimap and wheel agree on one hotspot.
            let _ = d
                .state
                .on_window_event(&d.window, &WindowEvent::CursorMoved { device_id, position });
            d.deadline = d.deadline.min(Instant::now() + Duration::from_millis(10));
        }
    }
    fn suspended(&mut self, _: &ActiveEventLoop) {
        if let Some(d) = self.desktop.as_mut() {
            d.pointer.reset(d.window.as_ref())
        }
    }
    fn exiting(&mut self, event: &ActiveEventLoop) {
        self.suspended(event)
    }
    fn about_to_wait(&mut self, event: &ActiveEventLoop) {
        let Some(d) = &mut self.desktop else { return };
        if Instant::now() >= d.deadline
            && let Err(e) = d.draw(event)
        {
            self.error = Some(e);
            event.exit();
            return;
        }
        event.set_control_flow(ControlFlow::WaitUntil(d.deadline))
    }
}
pub fn run(smoke: bool) -> Result<()> {
    let event = EventLoop::new()?;
    let mut app = App {
        smoke,
        ..Default::default()
    };
    event.run_app(&mut app)?;
    if let Some(e) = app.error {
        return Err(e);
    }
    Ok(())
}
