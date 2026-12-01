use std::os::raw::{c_int, c_void};

// UI embedding (task-337): the orb-ui panel in an NSView.

#[cfg(target_os = "macos")]
use egui::{Context as EguiContext, Ui};
#[cfg(target_os = "macos")]
use raw_window_handle::{AppKitWindowHandle, HasWindowHandle};
#[cfg(target_os = "macos")]
use egui_baseview::baseview::{HandlerError, Window};
#[cfg(target_os = "macos")]
use egui_baseview::baseview::dpi::{LogicalSize, Size};
#[cfg(target_os = "macos")]
use egui_baseview::RepaintNotifier;

/// The UI state for the embedded panel.
#[cfg(target_os = "macos")]
struct OrbEmbeddedApp {
    app: orb_ui::app::App,
}

#[cfg(target_os = "macos")]
impl egui_baseview::App for OrbEmbeddedApp {
    fn build(&mut self, ctx: EguiContext, _frame: &mut egui_baseview::Frame) -> Result<(), HandlerError> {
        egui_extras::install_image_loaders(&ctx);
        ctx.set_theme(egui::ThemePreference::Dark);
        Ok(())
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut egui_baseview::Frame) {
        self.app.show(ui);
    }
}

/// A wrapper for NSView that implements HasWindowHandle
#[cfg(target_os = "macos")]
struct ParentView(std::ptr::NonNull<c_void>);

#[cfg(target_os = "macos")]
impl HasWindowHandle for ParentView {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        Ok(unsafe { 
            raw_window_handle::WindowHandle::borrow_raw(
                raw_window_handle::RawWindowHandle::AppKit(
                    AppKitWindowHandle::new(self.0)
                )
            ) 
        })
    }
}

/// Attach the orb-ui panel to an NSView (macOS only).
#[unsafe(no_mangle)]
#[cfg(target_os = "macos")]
pub extern "C" fn orb_ui_attach(parent_ns_view: *mut c_void, width: c_int, height: c_int) -> *mut c_void {
    // Safety: parent_ns_view is an NSView* from AppKit
    if parent_ns_view.is_null() {
        return std::ptr::null_mut();
    }

    // Create the engine and load default song
    static TABLES: std::sync::OnceLock<std::sync::Arc<orb_engine::tables::Tables>> = std::sync::OnceLock::new();
    let tables = TABLES.get_or_init(|| std::sync::Arc::new(orb_engine::tables::Tables::new())).clone();
    let samples = rbm::standard::builtin_samples();
    let devices = orb_engine::frame::Devices::implemented(Some(samples));
    let mut engine = orb_engine::frame::Engine::new(tables, devices);

    // Load default song (empty)
    let rbs_song = rbs::Song::empty();
    let song = match orb_engine::load::convert(&rbs_song) {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };
    if let Err(_) = engine.load(&song) {
        return std::ptr::null_mut();
    }
    engine.activate(orb_engine::frame::Activation::NoneCurrent);
    engine.relocate();

    // Create the egui app
    let app = orb_ui::app::App::new(orb_ui::model::Panel::default(), None);
    
    // Create the repaint notifier
    let repaint_notifier = RepaintNotifier::new();
    
    // Create the egui-baseview window
    let parent_view = ParentView(unsafe { std::ptr::NonNull::new_unchecked(parent_ns_view as *mut c_void) });
    
    let settings = egui_baseview::EguiWindowSettings::new()
        .with_title("OpenRB-338")
        .with_size(Size::Logical(LogicalSize::new(width as f64, height as f64)))
        .with_resizable(false)
        .with_parent(Some(&parent_view))
        .with_repaint_notifier(repaint_notifier);
    
    let result = egui_baseview::EguiWindow::create(settings, OrbEmbeddedApp { app });
    
    match result {
        Ok(window) => {
            // Return the window pointer (Box::into_raw to avoid static on !Send Window)
            Box::into_raw(Box::new(window)) as *mut c_void
        }
        Err(e) => {
            eprintln!("Failed to create egui window: {:?}", e);
            std::ptr::null_mut()
        }
    }
}

/// Destroy the UI state.
#[unsafe(no_mangle)]
#[cfg(target_os = "macos")]
pub extern "C" fn orb_ui_destroy(win_ptr: *mut c_void) {
    // Drop the Window from Box::from_raw
    if !win_ptr.is_null() {
        unsafe {
            let _ = Box::from_raw(win_ptr as *mut Window);
        }
    }
}

/// Render the UI frame.
#[unsafe(no_mangle)]
#[cfg(target_os = "macos")]
pub extern "C" fn orb_ui_render() -> c_int {
    // The egui-baseview window handles its own rendering via the repaint notifier
    // This function is kept for compatibility but does nothing
    0
}

/// Update the UI (called from main render loop).
#[unsafe(no_mangle)]
#[cfg(target_os = "macos")]
pub extern "C" fn orb_ui_update() -> c_int {
    // The egui-baseview window handles its own rendering
    // This function is kept for compatibility but does nothing
    0
}
