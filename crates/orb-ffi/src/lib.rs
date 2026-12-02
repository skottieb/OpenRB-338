use std::ffi::c_void;
use std::sync::{Arc, Mutex};

use orb_engine::tables::Tables;
use orb_player::{Player, Audio, Snapshot, Tracks};
use rbs::{Song, rb1x::Song1x};

#[unsafe(no_mangle)]
pub extern "C" fn orb_engine_create() -> *mut c_void {
    let s = rbm::standard::builtin_samples();
    let (player, audio) = Player::new(Arc::new(Tables::new()), Some(s));
    let h = Box::into_raw(Box::new(H { player, audio, mix: Vec::new() })) as *mut c_void;
    unsafe { orb_engine_load_song(h, std::ptr::null()); }
    unsafe { orb_engine_set_playing(h, 1); }
    h
}

struct H {
    player: Player,
    audio: Audio,
    mix: Vec<f32>,
}

#[unsafe(no_mangle)]
pub extern "C" fn orb_engine_destroy(e: *mut c_void) {
    if !e.is_null() { drop(unsafe { Box::from_raw(e as *mut H) }); }
}

#[unsafe(no_mangle)]
pub extern "C" fn orb_engine_load_song(e: *mut c_void, p: *const i8) -> i32 {
    if e.is_null() { return -1; }
    let h = unsafe { &mut *(e as *mut H) };
    let path = if p.is_null() {
        "/Users/skottieb/Downloads/rb-songs/songs/Malaria - T.G. ViRUS.rbs".to_string()
    } else {
        unsafe { std::ffi::CStr::from_ptr(p) }
            .to_str()
            .ok()
            .unwrap_or_default()
            .to_string()
    };
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(err) => { eprintln!("orb: {path}: {err}"); return -1; }
    };
    let song = if rbs::rb1x::is_1x(&bytes) {
        let p = Song1x::parse(&bytes).map_err(|e| format!("1x: {e}")).unwrap();
        orb_engine::load::convert_1x(&p).map_err(|e| format!("1x convert: {e:?}")).unwrap()
    } else {
        match Song::parse(&bytes) {
            Ok(p) => orb_engine::load::convert(&p).map_err(|e| format!("convert: {e:?}")).unwrap(),
            Err(_) => {
                let p = Song1x::parse(&bytes).map_err(|e| format!("1x: {e}")).unwrap();
                orb_engine::load::convert_1x(&p).map_err(|e| format!("1x convert: {e:?}")).unwrap()
            }
        }
    };
    let samples = rbm::standard::builtin_samples();
    if let Err(err) = h.player.load(&song, Some(samples)) {
        eprintln!("orb load: {err:?}");
        return -1;
    }
    eprintln!("orb loaded {path}");
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn orb_engine_set_playing(e: *mut c_void, on: i32) -> i32 {
    if e.is_null() { return -1; }
    let h = unsafe { &mut *(e as *mut H) };
    let c = if on != 0 { orb_player::Command::Play } else { orb_player::Command::Stop };
    if h.player.send(c).is_err() { -1 } else { 0 }
}

#[unsafe(no_mangle)]
pub extern "C" fn orb_engine_process(
    e: *mut c_void, _i: *const *const f32, o: *mut *mut f32, n: i32,
) -> i32 {
    if e.is_null() || o.is_null() || n <= 0 { return -1; }
    let f = n as usize;
    let h = unsafe { &mut *(e as *mut H) };
    if h.mix.len() < f * 2 { h.mix.resize(f * 2, 0.0); }
    h.audio.render_f32(&mut h.mix[..f * 2]);
    unsafe {
        let l = *o;
        let r = *o.add(1);
        if l.is_null() || r.is_null() { return -1; }
        for i in 0..f {
            *l.add(i) = h.mix[i * 2];
            *r.add(i) = h.mix[i * 2 + 1];
        }
    }
    0
}

// SharedPort for UI link
pub struct SharedPort {
    player: Arc<Mutex<Player>>,
    snap: Snapshot,
    trks: Tracks,
}

impl orb_ui::link::Port for SharedPort {
    fn send(&mut self, c: orb_player::Command) -> Result<(), orb_player::Command> {
        let p = &mut *self.player.lock().unwrap_or_else(|e| e.into_inner());
        p.send(c)
    }

    fn snapshot(&mut self) -> &Snapshot {
        let p = &mut *self.player.lock().unwrap_or_else(|e| e.into_inner());
        self.snap = p.snapshot().clone();
        &self.snap
    }

    fn tracks(&mut self) -> &Tracks {
        let p = &mut *self.player.lock().unwrap_or_else(|e| e.into_inner());
        self.trks = p.tracks().clone();
        &self.trks
    }

    fn collect_garbage(&mut self) {
        let p = &mut *self.player.lock().unwrap_or_else(|e| e.into_inner());
        p.collect_garbage();
    }

    fn build(
        &self,
        song: &orb_engine::song::Song,
        samples: Option<Arc<orb_engine::samples::SampleSet>>,
    ) -> Result<Box<orb_engine::frame::Engine>, orb_engine::frame::LoadRefused> {
        let p = self.player.lock().unwrap_or_else(|e| e.into_inner());
        p.build(song, samples)
    }

    fn build_new(&self, samples: Option<Arc<orb_engine::samples::SampleSet>>) -> Box<orb_engine::frame::Engine> {
        let p = self.player.lock().unwrap_or_else(|e| e.into_inner());
        p.build_new(samples)
    }

    fn set_mod(&mut self, samples: Arc<orb_engine::samples::SampleSet>) -> Result<(), orb_player::Command> {
        let p = &mut *self.player.lock().unwrap_or_else(|e| e.into_inner());
        p.set_mod(samples)
    }

    fn records(&self) -> bool {
        false
    }

    fn follow_frames(&self) -> u64 {
        8192
    }
}

// EguiApp for egui_baseview
struct EguiApp {
    app: orb_ui::app::App,
}

impl egui_baseview::App for EguiApp {
    fn build(&mut self, _egui_ctx: egui::Context, frame: &mut egui_baseview::Frame) -> Result<(), baseview::HandlerError> {
        // Install image loaders for egui_extras
        egui_extras::install_image_loaders(&_egui_ctx);
        // Set dark theme
        _egui_ctx.set_theme(egui::ThemePreference::Dark);
        Ok(())
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut egui_baseview::Frame) {
        self.app.show(ui);
    }

    fn resized(&mut self, _size: baseview::WindowSize) {}

    fn zoom_factor_changed(&mut self, _zoom_factor: f32) {}
}

#[unsafe(no_mangle)]
pub extern "C" fn orb_ui_attach(parent_ns_view: *mut c_void, width: i32, height: i32) -> *mut c_void {
    use baseview::{dpi::LogicalSize, WindowSize};
    use egui_baseview::{EguiWindow, EguiWindowSettings};

    // Safety: assume standalone mode for FFI
    unsafe { baseview::assume_standalone_in_process() };

    let samples = rbm::standard::builtin_samples();
    let tables = Arc::new(Tables::new());

    // Create a proper player with samples
    let (player, _audio) = Player::new(tables.clone(), Some(samples.clone()));
    let player_arc = Arc::new(Mutex::new(player));

    let snap = Snapshot::default();
    let trks = Tracks::default();

    let mut app = orb_ui::app::App::new(orb_ui::model::Panel::default(), None);
    app.link = Some(orb_ui::link::Link::with_port(
        Box::new(SharedPort {
            player: player_arc,
            snap,
            trks,
        }),
        tables,
        Some(samples),
    ));
    app.menu = true;

    let egui_app = EguiApp { app };

    let settings = EguiWindowSettings::new()
        .with_title("Orb UI")
        .with_size(LogicalSize {
            width: width as f64,
            height: height as f64,
        });

    // TODO: set parent view if provided
    let _window = EguiWindow::create(settings, egui_app).unwrap();

    // Return a dummy pointer for now
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn orb_ui_destroy(_win_ptr: *mut c_void) {
    // No-op for now
}

#[unsafe(no_mangle)]
pub extern "C" fn orb_ui_render() -> i32 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn orb_ui_update() -> i32 {
    0
}
