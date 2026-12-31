//! Geofront – mecha tactical city defence and management.

mod base;
mod characters;
mod combat;
mod hud;
mod procgen;
mod render;
mod ui;
mod units;
mod world;

use std::path::PathBuf;

use combat::{Action, ApplyResult, CombatFx, Mission};
use log::info;
use units::LimbKind;
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::Window,
};

#[cfg(not(target_arch = "wasm32"))]
use std::time;
#[cfg(target_arch = "wasm32")]
use web_time as time;

pub fn run() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        env_logger::init();
    }
    #[cfg(target_arch = "wasm32")]
    {
        console_error_panic_hook::set_once();
        let _ = console_log::init_with_level(log::Level::Info);
        mount_embedded_assets();
    }

    info!("Geofront starting");

    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--smoke") {
        run_smoke();
        return;
    }

    // Native shaders come from blade_render::shader_dir() (+ optional overlays).
    // WASM mounts a build.rs-merged tree into the VFS.
    #[cfg(not(target_arch = "wasm32"))]
    {
        let stock = blade_render::shader_dir();
        if !stock.is_dir() {
            eprintln!(
                "Missing blade-render WGSL at {}\n\
                 Smoke test still works without shaders:\n\
                   cargo run -- --smoke",
                stock.display()
            );
            std::process::exit(1);
        }
    }

    let event_loop = EventLoop::new().expect("event loop");
    let mut app = App { game: None };
    event_loop.run_app(&mut app).expect("run");
}

/// Screenshot harness: GEOFRONT_DEMO=damage wounds the first Eva (limb
/// diagram colours), =sync raises every pilot's sync (CRITICAL / CORE stamps).
fn demo_setup(mission: &mut Mission) {
    match std::env::var("GEOFRONT_DEMO").as_deref() {
        Ok("damage") => {
            if let Some(m) = mission.mechs.iter_mut().find(|m| m.team == units::Team::Player) {
                m.apply_damage(LimbKind::LeftArm, 20.0);
                m.apply_damage(LimbKind::RightLeg, 36.0);
                m.apply_damage(LimbKind::RightArm, 90.0);
                m.apply_damage(LimbKind::Torso, 30.0);
            }
        }
        Ok("sync") => {
            for p in &mut mission.pilots {
                p.sync = 1.0;
            }
        }
        _ => {}
    }
}

fn run_smoke() {
    info!("Running combat smoke test");
    let mut mission = Mission::new_skirmish();
    mission.smoke_run(6);
    for line in &mission.log {
        println!("{line}");
    }
    if mission.is_won() {
        info!("Smoke finished: WIN");
    } else if mission.is_lost() {
        info!("Smoke finished: LOSS");
    } else {
        info!("Smoke finished: ongoing (turn {})", mission.turn);
    }
}

fn assets_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets")
}

/// Embed `assets/` (models) plus build.rs-merged WGSL into Blade's VFS for WASM.
#[cfg(target_arch = "wasm32")]
fn mount_embedded_assets() {
    use include_dir::{include_dir, Dir};
    static ASSETS: Dir = include_dir!("$CARGO_MANIFEST_DIR/assets");
    // Stock blade-render/code + assets/shaders overlays (see build.rs).
    static MERGED_SHADERS: Dir = include_dir!("$OUT_DIR/merged-shaders");
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets");
    fn walk(dir: &Dir, root: &std::path::Path) {
        for file in dir.files() {
            blade_engine::vfs::mount(root.join(file.path()), file.contents().to_vec());
        }
        for child in dir.dirs() {
            walk(child, root);
        }
    }
    walk(&ASSETS, &root);
    // Overlay/complete shaders at assets/shaders so Engine shader_path stays stable.
    let shader_root = root.join("shaders");
    for file in MERGED_SHADERS.files() {
        blade_engine::vfs::mount(shader_root.join(file.path()), file.contents().to_vec());
    }
    info!("Mounted embedded assets + merged shaders into VFS");
}

/// Native: `blade_render::shader_dir()` stock WGSL, with any `assets/shaders/*.wgsl`
/// overlays layered into `asset-cache/shaders` (Tokyo-3 `raster.wgsl` today).
#[cfg(not(target_arch = "wasm32"))]
fn native_shader_path(overlay_dir: &std::path::Path) -> String {
    use std::fs;
    let stock = blade_render::shader_dir();
    let has_overlay = fs::read_dir(overlay_dir)
        .ok()
        .map(|entries| {
            entries.flatten().any(|e| {
                e.path()
                    .extension()
                    .and_then(|x| x.to_str())
                    == Some("wgsl")
            })
        })
        .unwrap_or(false);
    if !has_overlay {
        return stock.to_string_lossy().into_owned();
    }
    let dest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("asset-cache/shaders");
    fs::create_dir_all(&dest).expect("asset-cache/shaders");
    for entry in fs::read_dir(&stock).expect("blade shader_dir") {
        let entry = entry.expect("stock entry");
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("wgsl") {
            continue;
        }
        let name = entry.file_name();
        let overlay = overlay_dir.join(&name);
        let src = if overlay.is_file() { overlay } else { path };
        fs::copy(&src, dest.join(&name)).unwrap_or_else(|e| {
            panic!("shader layer {} -> {}: {e}", src.display(), dest.display())
        });
    }
    dest.to_string_lossy().into_owned()
}

fn initial_view_mode() -> render::ViewMode {
    let from_env = std::env::var("GEOFRONT_VIEW").ok();
    #[cfg(target_arch = "wasm32")]
    let from_web = web_sys::window()
        .and_then(|w| w.location().search().ok())
        .and_then(|q| {
            let q = q.trim_start_matches('?');
            q.split('&').find_map(|pair| {
                let mut it = pair.splitn(2, '=');
                match (it.next(), it.next()) {
                    (Some("view"), Some(v)) => Some(v.to_string()),
                    _ => None,
                }
            })
        });
    #[cfg(not(target_arch = "wasm32"))]
    let from_web: Option<String> = None;
    match from_env.as_deref().or(from_web.as_deref()) {
        Some("battle") => render::ViewMode::Battle,
        Some("underground") => render::ViewMode::CityUnderground,
        Some("surface") => render::ViewMode::CitySurface,
        _ => render::ViewMode::CitySurface,
    }
}


/// Tokyo-3 dusk raster grade. Battle uses a darker canyon key so sodium
/// pools stay the bright points; surface overview keeps the existing dusk
/// look (already reads correctly from above).
fn dusk_raster_config(mode: render::ViewMode) -> blade_render::RasterConfig {
    let battle = mode == render::ViewMode::Battle;
    let cavern = mode == render::ViewMode::CityUnderground;
    // Lower evening sun, more grazing for long canyon shadows.
    let light_dir = mint::Vector3 {
        x: 0.78,
        y: 0.22,
        z: 0.12,
    };
    let (light_color, ambient_color, shadow_strength) = if cavern {
        // Geofront cavern: a dim amber key from the dome and a warm fill.
        (
            mint::Vector3 { x: 3.2, y: 1.35, z: 0.42 },
            mint::Vector3 { x: 0.12, y: 0.065, z: 0.04 },
            0.8,
        )
    } else if battle {
        // Dimmer warm key + tighter indigo fill. The close street camera
        // was blowing midtones toward noon under the surface-grade key.
        (
            mint::Vector3 {
                x: 2.25,
                y: 0.72,
                z: 0.20,
            },
            mint::Vector3 {
                x: 0.028,
                y: 0.022,
                z: 0.045,
            },
            0.90,
        )
    } else {
        (
            mint::Vector3 {
                x: 8.6,
                y: 3.15,
                z: 0.92,
            },
            mint::Vector3 {
                x: 0.08,
                y: 0.052,
                z: 0.07,
            },
            0.8,
        )
    };
    blade_render::RasterConfig {
        clear_color: blade_graphics::TextureColor::OpaqueBlack,
        light_dir: if cavern { mint::Vector3 { x: 0.16, y: 1.0, z: 0.1 } } else { light_dir },
        light_color,
        ambient_color,
        space_sky: cavern,
        // Tight ortho around the 8×8 plaza; dual receiver bias from
        // blade#390 keeps skinned Quaternius mechs lit under lavapipe.
        directional_shadows: Some(blade_render::DirectionalShadowConfig {
            resolution: 2048,
            distance: 48.0,
            depth: 180.0,
            strength: shadow_strength,
            normal_bias: 0.15,
            depth_bias: 0.07,
        }),
    }
}

struct QuitEvent;

/// Fraction of the window width covered by the 360-point side HUD.
/// Uses egui's pixels-per-point, which is the scale the panel is laid out in.
fn hud_frac(pixels_per_point: f32, width_px: f32) -> f32 {
    (360.0 * pixels_per_point / width_px.max(1.0)).clamp(0.0, 0.8)
}

/// Autoplay (lavapipe smoke) plays animations and turn pacing this much
/// faster than real time. Combat resolution is unchanged.
const AUTOPLAY_TIME_SCALE: f32 = 1.6;

struct Game {
    engine: blade_engine::Engine,
    window: Window,
    egui_state: egui_winit::State,
    mission: Mission,
    /// Records kept in memory across mission resets.
    base: base::Base,
    arena: render::Arena,
    view_mode: render::ViewMode,
    selected_player: u32,
    selected_enemy: u32,
    selected_limb: LimbKind,
    magi: hud::Magi,
    /// Seconds remaining of impact framing after an attack.
    impact_timer: f32,
    cam_smoother: render::CamSmoother,
    /// Delay between queued enemy actions.
    enemy_step_timer: f32,
    fly: render::FlyCam,
    /// Held keys. look_dx/dy/wheel are per-frame and cleared after apply.
    keys: render::MoveInput,
    dragging: bool,
    last_cursor: Option<(f32, f32)>,
    last_redraw: time::Instant,
    started_at: time::Instant,
    frame_count: u64,
    /// Exit after this many seconds (GEOFRONT_QUIT_AFTER / GEOFRONT_SCREENSHOT).
    quit_after: Option<f32>,
    /// When set, script a battle to victory for lavapipe playtests.
    autoplay: bool,
    /// Cooldown before the next autoplay action.
    autoplay_wait: f32,
    /// Seconds waited at start for asset cooks / first Idle bind.
    autoplay_warmup: f32,
    autoplay_done: bool,
    /// H / F1 toggles the camera/debug help block on the NERV HUD.
    show_help: bool,
}

impl Drop for Game {
    fn drop(&mut self) {
        self.engine.destroy();
    }
}

impl Game {
    fn new(event_loop: &ActiveEventLoop) -> Self {
        info!("Initializing Geofront (Blade + combat)");

        let window = event_loop
            .create_window(
                Window::default_attributes()
                    .with_title("Geofront — Mecha Tactical")
                    .with_inner_size(winit::dpi::LogicalSize::new(1100.0, 720.0)),
            )
            .expect("window");

        #[cfg(target_arch = "wasm32")]
        {
            use winit::dpi::PhysicalSize;
            use winit::platform::web::WindowExtWebSys as _;
            let canvas = window.canvas().expect("winit canvas");
            canvas.set_id(blade_graphics::CANVAS_ID);
            if let Some(web_window) = web_sys::window() {
                let width = web_window
                    .inner_width()
                    .ok()
                    .and_then(|v| v.as_f64())
                    .unwrap_or(1100.0) as u32;
                let height = web_window
                    .inner_height()
                    .ok()
                    .and_then(|v| v.as_f64())
                    .unwrap_or(720.0) as u32;
                let width = width.max(1);
                let height = height.max(1);
                canvas.set_width(width);
                canvas.set_height(height);
                let _ = window.request_inner_size(PhysicalSize::new(width, height));
            }
            web_sys::window()
                .and_then(|win| win.document())
                .and_then(|doc| doc.body())
                .and_then(|body| {
                    body.append_child(&web_sys::Element::from(canvas.clone()))
                        .ok()
                })
                .expect("couldn't append canvas");
            canvas.set_tab_index(0);
            let _ = canvas.focus();
            let style = canvas.style();
            let _ = style.set_property("outline", "none");
            let _ = style.set_property("touch-action", "none");
            let _ = style.set_property("cursor", "grab");
            let _ = style.set_property("width", "100%");
            let _ = style.set_property("height", "100%");
        }

        let assets = assets_dir();
        let ray_trace = std::env::var_os("GEOFRONT_RT").is_some();

        let mut engine = blade_engine::Engine::new(
            blade_engine::Presentation::Window(&window),
            &blade_engine::config::Engine {
                shader_path: {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        native_shader_path(&assets.join("shaders"))
                    }
                    #[cfg(target_arch = "wasm32")]
                    {
                        // Merged stock+overlay mounted here in mount_embedded_assets.
                        assets.join("shaders").to_string_lossy().into_owned()
                    }
                },
                data_path: assets.to_string_lossy().into_owned(),
                cache_path: "asset-cache".to_string(),
                time_step: 0.01,
                render_backend: if ray_trace {
                    blade_engine::config::RenderBackend::RayTracer
                } else {
                    blade_engine::config::RenderBackend::Rasterizer
                },
                gui_enabled: true,
            },
        );

        // Tokyo-3 dusk grade: low warm key, tight indigo fill, contact
        // shadows on (Blade skinned-receiver bias). Battle gets a darker
        // canyon key so sodium pools stay the bright points.
        engine.set_raster_config(dusk_raster_config(initial_view_mode()));

        let egui_context = egui::Context::default();
        egui_context.set_visuals(hud::Magi::theme());
        let egui_state = egui_winit::State::new(
            egui_context,
            egui::ViewportId::ROOT,
            &window,
            None,
            None,
            None,
        );

        let mut mission = Mission::new_skirmish();
        demo_setup(&mut mission);
        let view_mode = initial_view_mode();
        let autoplay = std::env::var_os("GEOFRONT_AUTOPLAY").is_some();
        // Denser Tokyo-3 scenes need ~150s under lavapipe on a fast runner and
        // >200s on the slower GitHub hosts (main 90d35b2 hit the 200s quit
        // before VICTORY). CI still passes QUIT_AFTER=120 until workflow OAuth can
        // bump smoke.yml; its step timeout is 8 min, so floor at 360s.
        let mut quit_after = std::env::var("GEOFRONT_QUIT_AFTER")
            .ok()
            .and_then(|s| s.parse::<f32>().ok())
            .or_else(|| {
                std::env::var("GEOFRONT_SCREENSHOT")
                    .ok()
                    .map(|_| 8.0_f32)
            });
        if autoplay {
            let floor = 360.0_f32;
            quit_after = Some(quit_after.map(|t| f32::max(t, floor)).unwrap_or(floor));
        }

        let base = base::Base::new();
        let arena = render::Arena::spawn(&mut engine, view_mode, &mission, base.surface_scars());
        let fly = render::FlyCam::for_mode(view_mode);

        Self {
            engine,
            window,
            egui_state,
            mission,
            base,
            arena,
            view_mode,
            selected_player: 0,
            // GEOFRONT_TARGET picks the initial target (screenshot harness).
            selected_enemy: std::env::var("GEOFRONT_TARGET").ok().and_then(|v| v.parse().ok()).unwrap_or(10),
            selected_limb: LimbKind::Torso,
            magi: hud::Magi::new(),
            impact_timer: 0.0,
            cam_smoother: render::CamSmoother::default(),
            enemy_step_timer: 0.0,
            fly,
            keys: render::MoveInput::default(),
            dragging: false,
            last_cursor: None,
            last_redraw: time::Instant::now(),
            started_at: time::Instant::now(),
            frame_count: 0,
            quit_after,
            autoplay,
            autoplay_wait: 0.0,
            autoplay_warmup: 2.5,
            autoplay_done: false,
            show_help: false,
        }
    }

    fn apply_key(&mut self, key: winit::keyboard::KeyCode, down: bool) {
        use winit::keyboard::KeyCode::*;
        match key {
            KeyW => self.keys.w = down,
            KeyA => self.keys.a = down,
            KeyS => self.keys.s = down,
            KeyD => self.keys.d = down,
            KeyQ => self.keys.q = down,
            KeyE => self.keys.e = down,
            ShiftLeft | ShiftRight => self.keys.shift = down,
            KeyH | F1 if down => self.show_help = !self.show_help,
            _ => {}
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn sample_web_input(&mut self) {
        use wasm_bindgen::JsValue;
        let Some(window) = web_sys::window() else {
            return;
        };
        if let Ok(keys) = js_sys::Reflect::get(&window, &JsValue::from_str("__gfKeys")) {
            let down = |code: &str| {
                js_sys::Reflect::get(&keys, &JsValue::from_str(code))
                    .ok()
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
            };
            self.keys.w = down("KeyW");
            self.keys.a = down("KeyA");
            self.keys.s = down("KeyS");
            self.keys.d = down("KeyD");
            self.keys.q = down("KeyQ") || down("Space");
            self.keys.e = down("KeyE") || down("ControlLeft") || down("ControlRight");
            self.keys.shift = down("ShiftLeft") || down("ShiftRight");
        }
        if let Ok(ptr) = js_sys::Reflect::get(&window, &JsValue::from_str("__gfPtr")) {
            let num = |name: &str| {
                js_sys::Reflect::get(&ptr, &JsValue::from_str(name))
                    .ok()
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0) as f32
            };
            let width = self.window.inner_size().width as f32;
            let over_hud = num("x") > (width - 370.0).max(0.0);
            if !over_hud {
                self.keys.look_dx += num("dx");
                self.keys.look_dy += num("dy");
                self.keys.wheel += num("wheel");
            }
            let _ = js_sys::Reflect::set(&ptr, &JsValue::from_str("dx"), &JsValue::from_f64(0.0));
            let _ = js_sys::Reflect::set(&ptr, &JsValue::from_str("dy"), &JsValue::from_f64(0.0));
            let _ =
                js_sys::Reflect::set(&ptr, &JsValue::from_str("wheel"), &JsValue::from_f64(0.0));
        }
        if let Ok(view) = js_sys::Reflect::get(&window, &JsValue::from_str("__gfView")) {
            if let Some(s) = view.as_string() {
                let mode = match s.as_str() {
                    "battle" => Some(render::ViewMode::Battle),
                    "surface" => Some(render::ViewMode::CitySurface),
                    "underground" => Some(render::ViewMode::CityUnderground),
                    _ => None,
                };
                if mode.is_some() {
                    let _ = js_sys::Reflect::set(
                        &window,
                        &JsValue::from_str("__gfView"),
                        &JsValue::from_str(""),
                    );
                }
                if let Some(mode) = mode {
                    self.handle_hud(ui::HudAction::SetView(mode));
                }
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn publish_controls_probe(&self) {
        use wasm_bindgen::JsValue;
        let Some(window) = web_sys::window() else {
            return;
        };
        let cam = js_sys::Object::new();
        let set = |obj: &js_sys::Object, k: &str, v: f64| {
            let _ = js_sys::Reflect::set(obj, &JsValue::from_str(k), &JsValue::from_f64(v));
        };
        set(&cam, "yaw", self.fly.yaw as f64);
        set(&cam, "pitch", self.fly.pitch as f64);
        set(&cam, "speed", self.fly.speed as f64);
        set(&cam, "x", self.fly.pos.x as f64);
        set(&cam, "y", self.fly.pos.y as f64);
        set(&cam, "z", self.fly.pos.z as f64);
        let _ = js_sys::Reflect::set(&window, &JsValue::from_str("__gfCam"), &cam);
        let mode = match self.view_mode {
            render::ViewMode::Battle => "battle",
            render::ViewMode::CitySurface => "surface",
            render::ViewMode::CityUnderground => "underground",
        };
        let _ = js_sys::Reflect::set(
            &window,
            &JsValue::from_str("__gfMode"),
            &JsValue::from_str(mode),
        );
    }

    fn on_event(&mut self, event: &WindowEvent) -> Result<ControlFlow, QuitEvent> {
        match event {
            WindowEvent::KeyboardInput {
                event:
                    winit::event::KeyEvent {
                        physical_key: winit::keyboard::PhysicalKey::Code(key_code),
                        state,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                let down = *state == winit::event::ElementState::Pressed;
                self.apply_key(*key_code, down);
                if down && *key_code == winit::keyboard::KeyCode::Escape {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        return Err(QuitEvent);
                    }
                }
            }
            WindowEvent::MouseInput {
                state,
                button: winit::event::MouseButton::Left,
                ..
            } => {
                let width = self.window.inner_size().width as f32;
                let over_hud = self
                    .last_cursor
                    .map(|(x, _)| x > width - 370.0)
                    .unwrap_or(false);
                self.dragging = *state == winit::event::ElementState::Pressed && !over_hud;
                if !self.dragging {
                    self.last_cursor = None;
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let pos = (position.x as f32, position.y as f32);
                if self.dragging {
                    if let Some((lx, ly)) = self.last_cursor {
                        self.keys.look_dx += pos.0 - lx;
                        self.keys.look_dy += pos.1 - ly;
                    }
                }
                self.last_cursor = Some(pos);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let width = self.window.inner_size().width as f32;
                let over_hud = self
                    .last_cursor
                    .map(|(x, _)| x > width - 370.0)
                    .unwrap_or(false);
                if !over_hud {
                    self.keys.wheel += match delta {
                        winit::event::MouseScrollDelta::LineDelta(_, y) => y * 24.0,
                        winit::event::MouseScrollDelta::PixelDelta(p) => p.y as f32,
                    };
                }
            }
            WindowEvent::Focused(false) => {
                self.keys = render::MoveInput::default();
                self.dragging = false;
            }
            _ => {}
        }

        let response = self.egui_state.on_window_event(&self.window, event);
        if response.repaint {
            self.window.request_redraw();
        }

        match *event {
            WindowEvent::CloseRequested => return Err(QuitEvent),
            WindowEvent::RedrawRequested => {
                if self.on_draw() {
                    return Err(QuitEvent);
                }
                return Ok(ControlFlow::Poll);
            }
            _ => {}
        }
        Ok(ControlFlow::Poll)
    }

    /// Default underground camera, or the launch push-in while the fly camera
    /// is still parked on that overview.
    fn launch_or_fly(&self) -> blade_engine::FrameCamera {
        if self.view_mode == render::ViewMode::CityUnderground && self.fly.at_underground_rest() {
            if let Some(cam) = self.arena.launch_camera() {
                return cam;
            }
        }
        self.fly.camera()
    }

    /// Returns true when a timed capture/quit should end the process.
    fn on_draw(&mut self) -> bool {
        let now = time::Instant::now();
        let raw_dt = (now - self.last_redraw).as_secs_f32();
        // Interactive play clamps dt so a hitch never skips an animation. The
        // lavapipe smoke runs at a few fps, where that clamp made game time
        // crawl behind wall time; autoplay keeps up with the wall clock and
        // plays at 1.6x (presentation pacing only, same combat resolution).
        let dt = if self.autoplay {
            raw_dt.min(0.25) * AUTOPLAY_TIME_SCALE
        } else {
            raw_dt.min(0.05)
        };
        self.last_redraw = now;
        self.frame_count += 1;
        if let Some(limit) = self.quit_after {
            let elapsed = now.duration_since(self.started_at).as_secs_f32();
            if elapsed >= limit {
                let ms = (elapsed * 1000.0) / self.frame_count.max(1) as f32;
                info!("Perf ({:?}): {} frames in {:.2}s ({:.1} ms/frame)", self.view_mode, self.frame_count, elapsed, ms);
                if let Ok(path) = std::env::var("GEOFRONT_SCREENSHOT") {
                    info!("Capture window ready for {path}");
                }
                return true;
            }
        }

        #[cfg(target_arch = "wasm32")]
        self.sample_web_input();

        // Asset cooking + physics step
        self.engine.update(dt);

        if self.impact_timer > 0.0 {
            self.impact_timer = (self.impact_timer - dt).max(0.0);
        }

        // Play enemy actions one-by-one so walks/punches read as a turn.
        if self.view_mode == render::ViewMode::Battle
            && self.mission.phase == combat::TurnPhase::Enemy
            && !self.magi.wipe_pending(&self.mission)
        {
            self.enemy_step_timer -= dt;
            if self.enemy_step_timer <= 0.0 {
                match self.mission.step_enemy_queue() {
                    Some(Action::Attack {
                        attacker_id,
                        target_id,
                        ..
                    }) => {
                        let from = self
                            .mission
                            .mech(attacker_id)
                            .map(|m| render::cell_to_world(m.position))
                            .unwrap_or(glam::Vec3::ZERO);
                        let to = self
                            .mission
                            .mech(target_id)
                            .map(|m| render::cell_to_world(m.position))
                            .unwrap_or(from + glam::Vec3::X);
                        let profile = self
                            .mission
                            .mech(attacker_id)
                            .map(render::AttackAnim::for_mech)
                            .unwrap_or(render::AttackAnim {
                                telegraph: 0.22,
                                strike: 0.55,
                                lunge: 0.55,
                                anim_speed: 1.15,
                                hit_duration: 0.48,
                            });
                        let absorbed = self.mission.pending_fx.iter().any(|fx| {
                            matches!(fx, CombatFx::AtFieldAbsorb { target_id: t } if *t == target_id)
                        });
                        let shattered = self.mission.pending_fx.iter().any(|fx| {
                            matches!(fx, CombatFx::AtFieldBreak { target_id: t } if *t == target_id)
                        });
                        let total = if absorbed {
                            self.arena.play_attack_ex(
                                attacker_id,
                                to - from,
                                profile,
                                Some(target_id),
                                true,
                                shattered,
                            )
                        } else {
                            self.arena.play_attack(
                                attacker_id,
                                to - from,
                                profile,
                                Some(target_id),
                            )
                        };
                        self.drain_combat_fx();
                        self.impact_timer = total.max(0.85);
                        self.enemy_step_timer = (total + 0.12).max(0.5);
                    }
                    Some(Action::Move { .. }) => {
                        self.enemy_step_timer = 0.38;
                    }
                    Some(_) => {
                        self.enemy_step_timer = 0.25;
                    }
                    None => {
                        self.mission.finish_enemy_turn();
                        self.drain_combat_fx();
                        self.enemy_step_timer = 0.0;
                    }
                }
            }
        }

        if self.autoplay {
            self.tick_autoplay(dt);
        }

        self.fly.apply(dt, self.keys);
        self.keys.look_dx = 0.0;
        self.keys.look_dy = 0.0;
        self.keys.wheel = 0.0;

        // Snapshot this frame's camera only for a pending debris burst. The
        // preview does not advance the camera smoother a second time.
        if self.arena.needs_debris_camera(&self.mission) {
            let size = self.window.inner_size();
            let w = size.width.max(1) as f32;
            let aspect = w / size.height.max(1) as f32;
            let cam = if self.fly.piloted {
                self.launch_or_fly()
            } else {
                self.cam_smoother.clone().step(
                    &self.mission,
                    self.selected_player,
                    self.selected_enemy,
                    self.impact_timer,
                    self.arena.camera_punch(),
                    render::CamView {
                        aspect,
                        hud_frac: hud_frac(self.egui_state.egui_ctx().pixels_per_point(), w),
                        push_in: self.magi.push_in(),
                        cross: self.arena.cross_pos(),
                        cross_age: self.arena.cross_age(),
                    },
                    dt,
                )
            };
            let hud_frac = hud_frac(self.egui_state.egui_ctx().pixels_per_point(), w);
            self.arena.set_debris_camera(&cam, aspect, hud_frac);
        }
        self.arena
            .tick(&mut self.engine, &self.mission, self.selected_player, dt);
        self.arena.sync_lights(&mut self.engine, &self.mission);

        // Before the HUD paints, so the first cross frame has the kill camera
        // and its Eva chevrons.
        let hud_camera = if self.fly.piloted || self.view_mode != render::ViewMode::Battle {
            self.launch_or_fly()
        } else {
            self.cam_smoother.clone().step(
                &self.mission,
                self.selected_player,
                self.selected_enemy,
                self.impact_timer,
                self.arena.camera_punch(),
                {
                    let size = self.window.inner_size();
                    let w = size.width.max(1) as f32;
                    render::CamView {
                        aspect: w / size.height.max(1) as f32,
                        hud_frac: hud_frac(self.egui_state.egui_ctx().pixels_per_point(), w),
                        push_in: self.magi.push_in(),
                        cross: self.arena.cross_pos(),
                        cross_age: self.arena.cross_age(),
                    }
                },
                dt,
            )
        };

        // Before the HUD paints, so the first frame of a kill already hides the tags.
        self.magi.set_cross(self.arena.cross_pos().is_some());
        // After set_cross: the first cross frame counts as a kill-camera frame.
        self.magi.set_camera(&hud_camera);
        let ppp = self.egui_state.egui_ctx().pixels_per_point().max(0.1);
        let pointer = self.last_cursor.map(|(x, y)| egui::pos2(x / ppp, y / ppp));
        self.magi.set_pointer(pointer, self.selected_limb);
        let raw_input = self.egui_state.take_egui_input(&self.window);
        let egui_context = self.egui_state.egui_ctx().clone();

        let mut hud_action = None;
        let egui_output = egui_context.run_ui(raw_input, |egui_ctx| {
            egui::SidePanel::right("hud")
                .exact_width(360.0)
                .resizable(false)
                .frame(
                    egui::Frame::new()
                        .fill(egui::Color32::from_rgb(8, 10, 14))
                        .inner_margin(12.0)
                        .stroke(egui::Stroke::new(
                            1.0_f32,
                            egui::Color32::from_rgb(232, 120, 32),
                        )),
                )
                .show(egui_ctx, |ui| {
                    hud_action = ui::side_hud(
                        ui,
                        &self.mission,
                        self.view_mode,
                        &mut self.selected_player,
                        &mut self.selected_enemy,
                        &mut self.selected_limb,
                        &mut self.show_help,
                    );
                });
            let (view, limb) = (self.view_mode, self.selected_limb);
            self.magi.show(egui_ctx, &self.mission, view, self.selected_player, self.selected_enemy, limb, dt);
            self.magi.record_result(&mut self.base, &self.mission);
            hud::Magi::show_command(egui_ctx, view, &self.base);
        });

        if let Some(action) = hud_action {
            self.handle_hud(action);
        }

        self.egui_state
            .handle_platform_output(&self.window, egui_output.platform_output);

        let primitives = self
            .egui_state
            .egui_ctx()
            .tessellate(egui_output.shapes, egui_output.pixels_per_point);

        let camera = if self.fly.piloted || self.view_mode != render::ViewMode::Battle {
            self.launch_or_fly()
        } else {
            self.cam_smoother.step(
                &self.mission,
                self.selected_player,
                self.selected_enemy,
                self.impact_timer,
                self.arena.camera_punch(),
                {
                    let size = self.window.inner_size();
                    let w = size.width.max(1) as f32;
                    render::CamView {
                        aspect: w / size.height.max(1) as f32,
                        hud_frac: hud_frac(self.egui_state.egui_ctx().pixels_per_point(), w),
                        push_in: self.magi.push_in(),
                        cross: self.arena.cross_pos(),
                        cross_age: self.arena.cross_age(),
                    }
                },
                dt,
            )
        };
        self.magi.set_camera(&camera);
        self.magi.set_cross(self.arena.cross_pos().is_some());
        let o = camera.transform.orientation;
        self.arena.face_crosses(glam::Quat::from_xyzw(o.v.x, o.v.y, o.v.z, o.s) * -glam::Vec3::Z);
        self.engine.render(
            &camera,
            &primitives,
            &egui_output.textures_delta,
            self.window.inner_size(),
            self.window.scale_factor() as f32,
        );

        #[cfg(target_arch = "wasm32")]
        self.publish_controls_probe();
        false
    }

    /// Scripted skirmish for lavapipe: warm up, attack, end turn, until VICTORY/DEFEAT.
    fn tick_autoplay(&mut self, dt: f32) {
        if self.view_mode != render::ViewMode::Battle {
            self.handle_hud(ui::HudAction::SetView(render::ViewMode::Battle));
            return;
        }
        if self.autoplay_warmup > 0.0 {
            self.autoplay_warmup -= dt;
            return;
        }
        if self.mission.is_won() || self.mission.is_lost() {
            if !self.autoplay_done {
                self.autoplay_done = true;
                if self.mission.is_won() {
                    info!("AUTOPLAY: VICTORY on turn {}", self.mission.turn);
                } else {
                    info!("AUTOPLAY: DEFEAT on turn {}", self.mission.turn);
                }
                // Quit shortly after the verdict (once the kill cross has played out);
                // the autoplay floor is only a cap.
                let soon = self.started_at.elapsed().as_secs_f32() + 3.2;
                self.quit_after = Some(self.quit_after.map_or(soon, |t| t.min(soon)));
            }
            return;
        }
        if self.mission.phase != combat::TurnPhase::Player {
            return;
        }
        if self.autoplay_wait > 0.0 {
            self.autoplay_wait -= dt;
            return;
        }

        // Prefer attacking with the selected living player; otherwise any living player.
        let attacker = self
            .mission
            .mech(self.selected_player)
            .filter(|m| !m.destroyed && matches!(m.team, units::Team::Player) && m.can_act())
            .map(|m| m.id)
            .or_else(|| {
                self.mission
                    .living_mechs(units::Team::Player)
                    .find(|m| m.can_act())
                    .map(|m| m.id)
            });

        if let Some(aid) = attacker {
            self.selected_player = aid;
            let from = self.mission.mech(aid).map(|m| m.position).unwrap();
            let target = self
                .mission
                .living_mechs(units::Team::Enemy)
                .min_by_key(|e| combat::Grid::manhattan(from, e.position))
                .map(|e| e.id);
            if let Some(tid) = target {
                self.selected_enemy = tid;
                let in_range = {
                    let a = self.mission.mech(aid).unwrap();
                    let e = self.mission.mech(tid).unwrap();
                    combat::Grid::manhattan(a.position, e.position) <= a.attack_range()
                };
                if in_range {
                    // Art review: GEOFRONT_AUTOPLAY_LIMBS=1 works the right arm
                    // first so a lost-limb frame can be captured.
                    let arm_first = std::env::var_os("GEOFRONT_AUTOPLAY_LIMBS").is_some()
                        && self
                            .mission
                            .mech(tid)
                            .and_then(|m| m.limbs.iter().find(|l| l.kind == LimbKind::RightArm))
                            .is_some_and(|l| l.hp > 0.0);
                    self.handle_hud(ui::HudAction::Attack {
                        attacker: aid,
                        target: tid,
                        limb: if arm_first { LimbKind::RightArm } else { LimbKind::Torso },
                    });
                    self.autoplay_wait = 1.35;
                    return;
                }
            }
            // No shot available for this unit — mark acted via Wait.
            self.handle_hud(ui::HudAction::Wait);
            self.autoplay_wait = 0.35;
            return;
        }

        // Everyone acted (or cannot) — end the player phase.
        self.handle_hud(ui::HudAction::EndTurn);
        self.autoplay_wait = 0.4;
    }

    fn handle_hud(&mut self, action: ui::HudAction) {
        match action {
            ui::HudAction::Attack {
                attacker,
                target,
                limb,
            } => {
                let from = self
                    .mission
                    .mech(attacker)
                    .map(|m| render::cell_to_world(m.position));
                let to = self
                    .mission
                    .mech(target)
                    .map(|m| render::cell_to_world(m.position));
                match self.mission.apply_action(Action::Attack {
                    attacker_id: attacker,
                    target_id: target,
                    limb,
                }) {
                    Ok(ApplyResult::Done) => {
                        let profile = self
                            .mission
                            .mech(attacker)
                            .map(render::AttackAnim::for_mech)
                            .unwrap_or(render::AttackAnim {
                                telegraph: 0.22,
                                strike: 0.55,
                                lunge: 0.55,
                                anim_speed: 1.15,
                                hit_duration: 0.48,
                            });
                        let absorbed = self.mission.pending_fx.iter().any(|fx| {
                            matches!(fx, CombatFx::AtFieldAbsorb { target_id: t } if *t == target)
                        });
                        let shattered = self.mission.pending_fx.iter().any(|fx| {
                            matches!(fx, CombatFx::AtFieldBreak { target_id: t } if *t == target)
                        });
                        if let (Some(f), Some(t)) = (from, to) {
                            let total = if absorbed {
                                self.arena.play_attack_ex(
                                    attacker,
                                    t - f,
                                    profile,
                                    Some(target),
                                    true,
                                    shattered,
                                )
                            } else {
                                self.arena.play_attack(
                                    attacker,
                                    t - f,
                                    profile,
                                    Some(target),
                                )
                            };
                            self.impact_timer = total.max(1.0);
                        } else {
                            self.impact_timer = profile.total().max(1.0);
                        }
                        self.drain_combat_fx();
                    }
                    Ok(ApplyResult::Skipped) => {
                        // Pilot locked up — log already records the refuse.
                    }
                    Err(e) => {
                        self.mission.log.push(format!("Attack failed: {e}"));
                    }
                }
            }
            ui::HudAction::Step(dir) => {
                if let Some(m) = self.mission.mech(self.selected_player) {
                    let to = m.position + dir.delta();
                    if let Err(e) = self.mission.apply_action(Action::Move {
                        unit_id: self.selected_player,
                        to,
                    }) {
                        self.mission.log.push(e);
                    }
                }
            }
            ui::HudAction::Rotate(sign) => {
                if let Some(m) = self.mission.mech(self.selected_player) {
                    let facing = if sign < 0 {
                        m.facing.rotate_ccw()
                    } else {
                        m.facing.rotate_cw()
                    };
                    if let Err(e) = self.mission.apply_action(Action::Rotate {
                        unit_id: self.selected_player,
                        facing,
                    }) {
                        self.mission.log.push(e);
                    }
                }
            }
            ui::HudAction::Wait => {
                if let Err(e) = self.mission.apply_action(Action::Wait {
                    unit_id: self.selected_player,
                }) {
                    self.mission.log.push(e);
                }
            }
            ui::HudAction::EndTurn => {
                if self.mission.phase == combat::TurnPhase::Player {
                    self.mission.begin_enemy_turn();
                    self.enemy_step_timer = 0.15;
                }
            }
            ui::HudAction::Reset => {
                self.mission = Mission::new_skirmish();
                self.base.begin_mission();
                self.magi.reset_phases();
                self.magi.clear_plan();
                self.selected_player = 0;
                self.selected_enemy = 10;
                self.selected_limb = LimbKind::Torso;
                self.impact_timer = 0.0;
                self.enemy_step_timer = 0.0;
                self.fly = render::FlyCam::for_mode(self.view_mode);
                if self.view_mode == render::ViewMode::Battle {
                    self.arena.clear(&mut self.engine);
                    self.arena =
                        render::Arena::spawn(&mut self.engine, self.view_mode, &self.mission, self.base.surface_scars());
                }
            }
            ui::HudAction::SetView(mode) => {
                if mode != self.view_mode {
                    self.arena.clear(&mut self.engine);
                    self.view_mode = mode;
                    self.impact_timer = 0.0;
                    self.enemy_step_timer = 0.0;
                    self.engine
                        .set_raster_config(dusk_raster_config(mode));
                    self.arena = render::Arena::spawn(&mut self.engine, mode, &self.mission, self.base.surface_scars());
                    self.fly = render::FlyCam::for_mode(mode);
                }
            }
        }
    }

    fn drain_combat_fx(&mut self) {
        for fx in self.mission.take_fx() {
            match fx {
                CombatFx::CoreFlash { target_id } => {
                    self.arena.spawn_core_flash(target_id);
                }
                CombatFx::CoreCrack { target_id } => {
                    self.arena.spawn_core_crack(target_id);
                }
                r @ CombatFx::Result { .. } => {
                    self.magi.result(&self.mission, r);
                }
                CombatFx::Strike { attacker_id, target_id, limb } => {
                    self.magi.strike(&self.mission, attacker_id, target_id, limb);
                }
                _ => {}
            }
        }
    }
}

struct App {
    game: Option<Game>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.game.is_none() {
            self.game = Some(Game::new(event_loop));
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(game) = self.game.as_ref() {
            game.window.request_redraw();
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        let Some(game) = self.game.as_mut() else {
            return;
        };
        match game.on_event(&event) {
            Ok(control_flow) => event_loop.set_control_flow(control_flow),
            Err(QuitEvent) => event_loop.exit(),
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod web_start {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    pub fn start() {
        crate::run();
    }
}
