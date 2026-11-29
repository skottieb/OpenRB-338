use crate::{Audio, Command, Player};
use orb_engine::tables::Tables;
use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

struct H { player: Player, audio: Audio, mix: Vec<f32> }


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
    let s = rbm::standard::builtin_samples();
    let (player, audio) = Player::new(Arc::new(Tables::new()), Some(s));
    let h = Box::into_raw(Box::new(H { player, audio, mix: Vec::new() })) as *mut c_void;
    unsafe { orb_engine_load_song(h, std::ptr::null()); }
    unsafe { orb_engine_set_playing(h, 1); }
    h
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn orb_engine_destroy(e: *mut c_void) {
    if !e.is_null() { drop(unsafe { Box::from_raw(e as *mut H) }); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn orb_engine_load_song(e: *mut c_void, p: *const c_char) -> i32 {
    if e.is_null() { return -1; }
    let h = unsafe { &mut *(e as *mut H) };
    let path = path_of(p);
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(err) => { eprintln!("orb: {path}: {err}"); return -1; }
    };
    let song = match load_engine(&bytes) {
        Ok(s) => s,
        Err(err) => { eprintln!("orb parse: {err}"); return -1; }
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
pub unsafe extern "C" fn orb_engine_set_playing(e: *mut c_void, on: i32) -> i32 {
    if e.is_null() { return -1; }
    let h = unsafe { &mut *(e as *mut H) };
    let c = if on != 0 { Command::Play } else { Command::Stop };
    if h.player.send(c).is_err() { -1 } else { 0 }
}

static HIT: AtomicBool = AtomicBool::new(false);

#[unsafe(no_mangle)]
pub unsafe extern "C" fn orb_engine_process(
    e: *mut c_void, _i: *const *const f32, o: *mut *mut f32, n: i32,
) -> i32 {
    if e.is_null() || o.is_null() || n <= 0 { return -1; }
    let f = n as usize;
    let h = unsafe { &mut *(e as *mut H) };
    if h.mix.len() < f * 2 { h.mix.resize(f * 2, 0.0); }
    h.audio.render_f32(&mut h.mix[..f * 2]);
    if !HIT.swap(true, Ordering::Relaxed) { eprintln!("orb render {f}"); }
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
