use std::ffi::{CStr, c_char};
use std::os::raw::{c_int, c_void};
use std::sync::{Arc, Mutex, OnceLock};

use orb_engine::samples::SampleSet;
use orb_engine::tables::Tables;
use orb_player::{Audio, Command, Player, Snapshot, Tracks};
use rbs::{Song, rb1x::Song1x};

#[cfg(target_os = "macos")]
use egui::Context as EguiContext;
#[cfg(target_os = "macos")]
use egui_baseview::baseview::dpi::{LogicalSize, Size};
#[cfg(target_os = "macos")]
use egui_baseview::baseview::{HandlerError, Window, WindowSize};
#[cfg(target_os = "macos")]
use egui_baseview::{EguiWindow, EguiWindowSettings, Frame, RepaintNotifier};
#[cfg(target_os = "macos")]
use raw_window_handle::{AppKitWindowHandle, HasWindowHandle};

static SHARED_PLAYER: OnceLock<Mutex<Option<Arc<Mutex<Player>>>>> = OnceLock::new();
static SHARED_TABLES: OnceLock<Arc<Tables>> = OnceLock::new();
static SHARED_SAMPLES: OnceLock<Arc<SampleSet>> = OnceLock::new();

fn tables() -> Arc<Tables> { SHARED_TABLES.get_or_init(|| Arc::new(Tables::new())).clone() }
fn samples() -> Arc<SampleSet> { SHARED_SAMPLES.get_or_init(|| rbm::standard::builtin_samples()).clone() }

fn shared_player() -> Arc<Mutex<Player>> {
    let cell = SHARED_PLAYER.get_or_init(|| Mutex::new(None));
    let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = guard.as_ref() { p.clone() } else {
        let (p, _a) = Player::new(tables(), Some(samples()));
        let arc = Arc::new(Mutex::new(p));
        *guard = Some(arc.clone());
        arc
    }
}

struct EngineHandle { player: Arc<Mutex<Player>>, audio: Audio, mix: Vec<f32> }

fn parse_song(bytes: &[u8]) -> Result<orb_engine::song::Song, String> {
    if rbs::rb1x::is_1x(bytes) {
        let p = Song1x::parse(bytes).map_err(|e| format!("1x: {e}"))?;
        return orb_engine::load::convert_1x(&p).map_err(|e| format!("1x: {e:?}"));
    }
    match Song::parse(bytes) {
        Ok(p) => orb_engine::load::convert(&p).map_err(|e| format!("convert: {e:?}")),
        Err(e4) => match Song1x::parse(bytes) {
            Ok(p) => orb_engine::load::convert_1x(&p).map_err(|e| format!("1x: {e:?}")),
            Err(e1) => Err(format!("{e4}; {e1}")),
        },
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn orb_engine_create() -> *mut c_void {
    let (p, audio) = Player::new(tables(), Some(samples()));
    let player = Arc::new(Mutex::new(p));
    *SHARED_PLAYER.get_or_init(|| Mutex::new(None)).lock().unwrap_or_else(|e| e.into_inner()) = Some(player.clone());
    let h = Box::into_raw(Box::new(EngineHandle { player, audio, mix: Vec::with_capacity(4096) })) as *mut c_void;
    let default_song = "/Users/skottieb/Downloads/rb-songs/songs/Malaria - T.G. ViRUS.rbs";
    if std::path::Path::new(default_song).exists() {
        let c_path = std::ffi::CString::new(default_song).unwrap();
        orb_engine_load_song(h, c_path.as_ptr());
        orb_engine_set_playing(h, 1);
    }
    h
}

#[unsafe(no_mangle)]
pub extern "C" fn orb_engine_destroy(e: *mut c_void) {
    if !e.is_null() { drop(unsafe { Box::from_raw(e as *mut EngineHandle) }); }
}

#[unsafe(no_mangle)]
pub extern "C" fn orb_engine_load_song(e: *mut c_void, p: *const c_char) -> c_int {
    if e.is_null() || p.is_null() { return -1; }
    let h = unsafe { &mut *(e as *mut EngineHandle) };
    let Ok(path) = unsafe { CStr::from_ptr(p) }.to_str() else { return -1; };
    let Ok(bytes) = std::fs::read(path) else { return -1; };
    let Ok(song) = parse_song(&bytes) else { return -1; };
    if h.player.lock().unwrap_or_else(|e| e.into_inner()).load(&song, Some(samples())).is_err() { -1 } else { 0 }
}

#[unsafe(no_mangle)]
pub extern "C" fn orb_engine_set_playing(e: *mut c_void, on: c_int) -> c_int {
    if e.is_null() { return -1; }
    let h = unsafe { &mut *(e as *mut EngineHandle) };
    let cmd = if on != 0 { Command::Play } else { Command::Stop };
    if h.player.lock().unwrap_or_else(|e| e.into_inner()).send(cmd).is_err() { -1 } else { 0 }
}

#[unsafe(no_mangle)]
pub extern "C" fn orb_engine_midi(e: *mut c_void, status: u8, _d1: u8, _d2: u8) -> c_int {
    if e.is_null() { return -1; }
    let h = unsafe { &mut *(e as *mut EngineHandle) };
    let mut g = h.player.lock().unwrap_or_else(|e| e.into_inner());
    match status & 0xF0 { 0xFA => { let _ = g.send(Command::Play); } 0xFC => { let _ = g.send(Command::Stop); } _ => {} }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn orb_engine_process(e: *mut c_void, _i: *const *const f32, o: *mut *mut f32, n: c_int) -> c_int {
    if e.is_null() || o.is_null() || n <= 0 { return -1; }
    let f = n as usize;
    let h = unsafe { &mut *(e as *mut EngineHandle) };
    if h.mix.len() < f * 2 { return -1; }
    h.audio.render_f32(&mut h.mix[..f * 2]);
    unsafe {
        let (l, r) = (*o, *o.add(1));
        if l.is_null() || r.is_null() { return -1; }
        for i in 0..f { *l.add(i) = h.mix[i * 2]; *r.add(i) = h.mix[i * 2 + 1]; }
    }
    0
}

#[cfg(target_os = "macos")]
struct SharedPort { player: Arc<Mutex<Player>>, snap: Snapshot, trks: Tracks }

#[cfg(target_os = "macos")]
impl orb_ui::link::Port for SharedPort {
    fn send(&mut self, c: Command) -> Result<(), Command> { self.player.lock().unwrap_or_else(|e| e.into_inner()).send(c) }
    fn snapshot(&mut self) -> &Snapshot { self.snap = *self.player.lock().unwrap_or_else(|e| e.into_inner()).snapshot(); &self.snap }
    fn tracks(&mut self) -> &Tracks { self.trks = self.player.lock().unwrap_or_else(|e| e.into_inner()).tracks().clone(); &self.trks }
    fn collect_garbage(&mut self) { self.player.lock().unwrap_or_else(|e| e.into_inner()).collect_garbage(); }
    fn build(&self, song: &orb_engine::song::Song, s: Option<Arc<SampleSet>>) -> Result<Box<orb_engine::frame::Engine>, orb_engine::frame::LoadRefused> { self.player.lock().unwrap_or_else(|e| e.into_inner()).build(song, s) }
    fn build_new(&self, s: Option<Arc<SampleSet>>) -> Box<orb_engine::frame::Engine> { self.player.lock().unwrap_or_else(|e| e.into_inner()).build_new(s) }
    fn set_mod(&mut self, s: Arc<SampleSet>) -> Result<(), Command> { self.player.lock().unwrap_or_else(|e| e.into_inner()).set_mod(s) }
}

#[cfg(target_os = "macos")]
struct OrbEmbeddedApp { app: orb_ui::app::App }

#[cfg(target_os = "macos")]
impl egui_baseview::App for OrbEmbeddedApp {
    fn build(&mut self, ctx: EguiContext, _frame: &mut Frame) -> Result<(), HandlerError> {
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
    let mut app = orb_ui::app::App::new(orb_ui::model::Panel::default(), None);
    app.link = Some(orb_ui::link::Link::with_port(Box::new(SharedPort { player: shared_player(), snap: Snapshot::default(), trks: Tracks::default() }), tables(), Some(samples())));
    app.samples = Some(samples());
    app.menu = true;
    let pv = ParentView(unsafe { std::ptr::NonNull::new_unchecked(parent_ns_view) });
    let settings = EguiWindowSettings::new().with_title("OpenRB-338").with_size(Size::Logical(LogicalSize::new(width as f64, height as f64))).with_resizable(true).with_parent(Some(&pv)).with_repaint_notifier(RepaintNotifier::new());
    match EguiWindow::create(settings, OrbEmbeddedApp { app }) {
        Ok(w) => Box::into_raw(Box::new(w)) as *mut c_void,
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
