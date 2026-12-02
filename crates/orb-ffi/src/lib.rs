use std::ffi::{CStr, c_char};
use std::os::raw::{c_int, c_void};
use std::sync::{Arc, Mutex, OnceLock};

#[cfg(target_os = "macos")]
use egui_baseview::baseview::dpi::{LogicalSize, Size};
#[cfg(target_os = "macos")]
use egui_baseview::baseview::{HandlerError, Window, WindowSize};
#[cfg(target_os = "macos")]
use egui_baseview::{EguiWindow, EguiWindowSettings, Frame, RepaintNotifier};
#[cfg(target_os = "macos")]
use raw_window_handle::{AppKitWindowHandle, HasWindowHandle};

static SHARED_PLAYER: OnceLock<Mutex<Option<Arc<Mutex<orb_player::Player>>>>> = OnceLock::new();
static SHARED_TABLES: OnceLock<Arc<orb_engine::tables::Tables>> = OnceLock::new();
static SHARED_SAMPLES: OnceLock<Arc<orb_engine::samples::SampleSet>> = OnceLock::new();

fn shared_player() -> Arc<Mutex<orb_player::Player>> {
    let tables = SHARED_TABLES.get_or_init(|| Arc::new(orb_engine::tables::Tables::new())).clone();
    let samples = SHARED_SAMPLES.get_or_init(|| rbm::standard::builtin_samples()).clone();
    let cell = SHARED_PLAYER.get_or_init(|| Mutex::new(None));
    let mut guard = cell.lock().unwrap();
    if let Some(p) = guard.as_ref() { p.clone() } else {
        let (p, _a) = orb_player::Player::new(tables, Some(samples));
        let arc = Arc::new(Mutex::new(p));
        *guard = Some(arc.clone());
        arc
    }
}

struct H { player: Arc<Mutex<orb_player::Player>>, audio: orb_player::Audio, mix: Vec<f32> }

fn load_engine(bytes: &[u8]) -> Result<orb_engine::song::Song, String> {
    if rbs::rb1x::is_1x(bytes) {
        let p = rbs::rb1x::Song1x::parse(bytes).map_err(|e| format!("1x: {e}"))?;
        return orb_engine::load::convert_1x(&p).map_err(|e| format!("1x convert: {e:?}"));
    }
    match rbs::Song::parse(bytes) {
        Ok(p) => orb_engine::load::convert(&p).map_err(|e| format!("convert: {e:?}")),
        Err(e4) => match rbs::rb1x::Song1x::parse(bytes) {
            Ok(p) => orb_engine::load::convert_1x(&p).map_err(|e| format!("1x convert: {e:?}")),
            Err(e1) => Err(format!("{e4}; 1x: {e1}")),
        },
    }
}

fn path_of(p: *const c_char) -> String {
    if !p.is_null() {
        if let Ok(s) = unsafe { CStr::from_ptr(p) }.to_str() {
            if !s.is_empty() { return s.to_string(); }
        }
    }
    "/Users/skottieb/Downloads/rb-songs/songs/Malaria - T.G. ViRUS.rbs".into()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn orb_engine_create() -> *mut c_void {
    let tables = SHARED_TABLES.get_or_init(|| Arc::new(orb_engine::tables::Tables::new())).clone();
    let samples = SHARED_SAMPLES.get_or_init(|| rbm::standard::builtin_samples()).clone();
    let (p, audio) = orb_player::Player::new(tables, Some(samples));
    let player = Arc::new(Mutex::new(p));
    *SHARED_PLAYER.get_or_init(|| Mutex::new(None)).lock().unwrap() = Some(player.clone());
    let h = Box::into_raw(Box::new(H { player, audio, mix: Vec::new() })) as *mut c_void;
    unsafe { orb_engine_load_song(h, std::ptr::null()); orb_engine_set_playing(h, 1); }
    h
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn orb_engine_destroy(e: *mut c_void) {
    if !e.is_null() { drop(unsafe { Box::from_raw(e as *mut H) }); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn orb_engine_load_song(e: *mut c_void, p: *const c_char) -> c_int {
    if e.is_null() { return -1; }
    let h = unsafe { &mut *(e as *mut H) };
    let path = path_of(p);
    let Ok(bytes) = std::fs::read(&path) else { return -1; };
    let Ok(song) = load_engine(&bytes) else { return -1; };
    let samples = SHARED_SAMPLES.get_or_init(|| rbm::standard::builtin_samples()).clone();
    if h.player.lock().unwrap().load(&song, Some(samples)).is_err() { return -1; }
    eprintln!("orb loaded {path}");
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn orb_engine_set_playing(e: *mut c_void, on: c_int) -> c_int {
    if e.is_null() { return -1; }
    let h = unsafe { &mut *(e as *mut H) };
    let c = if on != 0 { orb_player::Command::Play } else { orb_player::Command::Stop };
    if h.player.lock().unwrap().send(c).is_err() { -1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn orb_engine_process(e: *mut c_void, _i: *const *const f32, o: *mut *mut f32, n: c_int) -> c_int {
    if e.is_null() || o.is_null() || n <= 0 { return -1; }
    let f = n as usize;
    let h = unsafe { &mut *(e as *mut H) };
    if h.mix.len() < f * 2 { h.mix.resize(f * 2, 0.0); }
    h.audio.render_f32(&mut h.mix[..f * 2]);
    unsafe {
        let (l, r) = (*o, *o.add(1));
        if l.is_null() || r.is_null() { return -1; }
        for i in 0..f { *l.add(i) = h.mix[i * 2]; *r.add(i) = h.mix[i * 2 + 1]; }
    }
    0
}

#[cfg(target_os = "macos")]
struct SharedPort { player: Arc<Mutex<orb_player::Player>>, snap: orb_player::Snapshot, trks: orb_player::Tracks }

#[cfg(target_os = "macos")]
impl orb_ui::link::Port for SharedPort {
    fn send(&mut self, c: orb_player::Command) -> Result<(), orb_player::Command> { self.player.lock().unwrap().send(c) }
    fn snapshot(&mut self) -> &orb_player::Snapshot { self.snap = *self.player.lock().unwrap().snapshot(); &self.snap }
    fn tracks(&mut self) -> &orb_player::Tracks { self.trks = self.player.lock().unwrap().tracks().clone(); &self.trks }
    fn collect_garbage(&mut self) { self.player.lock().unwrap().collect_garbage(); }
    fn build(&self, song: &orb_engine::song::Song, samples: Option<Arc<orb_engine::samples::SampleSet>>) -> Result<Box<orb_engine::frame::Engine>, orb_engine::frame::LoadRefused> { self.player.lock().unwrap().build(song, samples) }
    fn build_new(&self, samples: Option<Arc<orb_engine::samples::SampleSet>>) -> Box<orb_engine::frame::Engine> { self.player.lock().unwrap().build_new(samples) }
    fn set_mod(&mut self, samples: Arc<orb_engine::samples::SampleSet>) -> Result<(), orb_player::Command> { self.player.lock().unwrap().set_mod(samples) }
}

#[cfg(target_os = "macos")]
struct EguiApp { app: orb_ui::app::App }

#[cfg(target_os = "macos")]
impl egui_baseview::App for EguiApp {
    fn build(&mut self, ctx: egui::Context, _frame: &mut Frame) -> Result<(), HandlerError> {
        egui_extras::install_image_loaders(&ctx);
        ctx.set_theme(egui::ThemePreference::Dark);
        Ok(())
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut Frame) { self.app.show(ui); }
    fn resized(&mut self, _size: WindowSize) {}
    fn zoom_factor_changed(&mut self, _zoom_factor: f32) {}
}

#[cfg(target_os = "macos")]
struct ParentView(std::ptr::NonNull<c_void>);

#[cfg(target_os = "macos")]
impl HasWindowHandle for ParentView {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(raw_window_handle::RawWindowHandle::AppKit(AppKitWindowHandle::new(self.0))) })
    }
}

#[unsafe(no_mangle)]
#[cfg(target_os = "macos")]
pub extern "C" fn orb_ui_attach(parent_ns_view: *mut c_void, width: c_int, height: c_int) -> *mut c_void {
    if parent_ns_view.is_null() { return std::ptr::null_mut(); }
    let player = shared_player();
    let tables = SHARED_TABLES.get().unwrap().clone();
    let samples = SHARED_SAMPLES.get().unwrap().clone();
    let mut app = orb_ui::app::App::new(orb_ui::model::Panel::default(), None);
    app.link = Some(orb_ui::link::Link::with_port(Box::new(SharedPort { player, snap: Default::default(), trks: Default::default() }), tables, Some(samples.clone())));
    app.samples = Some(samples);
    app.menu = true;
    let pv = ParentView(unsafe { std::ptr::NonNull::new_unchecked(parent_ns_view) });
    let settings = EguiWindowSettings::new().with_title("OpenRB-338").with_size(Size::Logical(LogicalSize::new(width as f64, height as f64))).with_resizable(false).with_parent(Some(&pv)).with_repaint_notifier(RepaintNotifier::new());
    match EguiWindow::create(settings, EguiApp { app }) {
        Ok(window) => Box::into_raw(Box::new(window)) as *mut c_void,
        Err(e) => { eprintln!("orb_ui_attach failed: {e:?}"); std::ptr::null_mut() }
    }
}

#[unsafe(no_mangle)]
#[cfg(target_os = "macos")]
pub extern "C" fn orb_ui_destroy(win_ptr: *mut c_void) {
    if !win_ptr.is_null() { unsafe { let _ = Box::from_raw(win_ptr as *mut Window); } }
}

#[unsafe(no_mangle)]
#[cfg(target_os = "macos")]
pub extern "C" fn orb_ui_render() -> c_int { 0 }

#[unsafe(no_mangle)]
#[cfg(target_os = "macos")]
pub extern "C" fn orb_ui_update() -> c_int { 0 }
