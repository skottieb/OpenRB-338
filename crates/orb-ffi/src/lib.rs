use std::ffi::CStr;
use std::os::raw::{c_char, c_int, c_void};
use std::sync::{Arc, OnceLock};

use orb_engine::frame::{Activation, Devices, Engine, MAX_FRAMES};
use orb_engine::song::Song;
use orb_engine::tables::Tables;

const STACK_BUF_FRAMES: usize = 4096;

#[unsafe(no_mangle)]
pub extern "C" fn orb_engine_create() -> *mut c_void {
    static TABLES: OnceLock<Arc<Tables>> = OnceLock::new();
    let tables = TABLES.get_or_init(|| Arc::new(Tables::new())).clone();

    let samples = rbm::standard::builtin_samples();
    let devices = Devices::implemented(Some(samples));
    let mut engine = Engine::new(tables, devices);
    engine.activate(Activation::NoneCurrent);
    Box::into_raw(Box::new(engine)) as *mut c_void
}

#[unsafe(no_mangle)]
pub extern "C" fn orb_engine_destroy(ptr: *mut c_void) {
    if ptr.is_null() {
        return;
    }
    unsafe {
        let _ = Box::from_raw(ptr as *mut Engine);
    }
}

fn load_song_from_path(path: &str) -> Result<Song, ()> {
    let data = std::fs::read(path).map_err(|_| ())?;
    if rbs::rb1x::is_1x(&data) {
        let parsed = rbs::rb1x::Song1x::parse(&data).map_err(|_| ())?;
        orb_engine::load::convert_1x(&parsed).map_err(|_| ())
    } else {
        let parsed = rbs::Song::parse(&data).map_err(|_| ())?;
        orb_engine::load::convert(&parsed).map_err(|_| ())
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn orb_engine_load_song(ptr: *mut c_void, path: *const c_char) -> c_int {
    if ptr.is_null() || path.is_null() {
        return -1;
    }
    let engine = unsafe { &mut *(ptr as *mut Engine) };
    let path_str = match unsafe { CStr::from_ptr(path) }.to_str() {
        Ok(s) => s,
        Err(_) => return -2,
    };
    match load_song_from_path(path_str) {
        Ok(song) => match engine.load(&song) {
            Ok(()) => {
                engine.activate(Activation::NoneCurrent);
                engine.relocate();
                engine.frame.seq.play(&mut engine.frame.devices);
                0
            }
            Err(_) => -3,
        },
        Err(()) => -4,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn orb_engine_set_playing(ptr: *mut c_void, playing: c_int) {
    if ptr.is_null() {
        return;
    }
    let engine = unsafe { &mut *(ptr as *mut Engine) };
    if playing != 0 {
        engine.frame.seq.play(&mut engine.frame.devices);
    } else {
        engine.frame.seq.stop(&mut engine.frame.devices);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn orb_engine_process(
    ptr: *mut c_void,
    _inputs: *const *const f32,
    outputs: *mut *mut f32,
    frames: c_int,
) -> c_int {
    if ptr.is_null() || outputs.is_null() || frames <= 0 {
        return -1;
    }
    let engine = unsafe { &mut *(ptr as *mut Engine) };
    let total_frames = (frames as usize).min(MAX_FRAMES);

    let out_l = unsafe { *outputs };
    let out_r = unsafe { *outputs.add(1) };
    if out_l.is_null() || out_r.is_null() {
        return -2;
    }

    let mut int_buf = [0i16; 2 * STACK_BUF_FRAMES];
    let mut offset = 0;
    while offset < total_frames {
        let chunk = (total_frames - offset).min(STACK_BUF_FRAMES);
        engine.render(&mut int_buf[..2 * chunk], chunk);
        for i in 0..chunk {
            unsafe {
                *out_l.add(offset + i) = int_buf[i * 2] as f32 / 32768.0;
                *out_r.add(offset + i) = int_buf[i * 2 + 1] as f32 / 32768.0;
            }
        }
        offset += chunk;
    }
    0
}
