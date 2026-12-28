//! A core that reads a `.m3u` and names its disk copies as applewin does (source 27fb3fb): `parentOf` and
//! `uniqueCopyName` cut a path at its last `/` only, so under Windows a list given as `C:\...` is refused.
//! It saves at each frame ('S' in the first byte) on the copies of the disks of its two drives.
//!
//! Built by `apple_playlist_paths.rs` with `rustc` alone, so that Windows needs no C compiler.

use std::ffi::{CStr, CString, c_char, c_void};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

type Environment = extern "C" fn(u32, *mut c_void) -> bool;
type Video = extern "C" fn(*const c_void, u32, u32, usize);

#[repr(C)]
struct Variable {
    key: *const c_char,
    value: *const c_char,
}

#[repr(C)]
pub struct GameInfo {
    path: *const c_char,
    data: *const c_void,
    size: usize,
    meta: *const c_char,
}

#[repr(C)]
pub struct SystemInfo {
    name: *const c_char,
    version: *const c_char,
    extensions: *const c_char,
    need_fullpath: bool,
    block_extract: bool,
}

#[repr(C)]
pub struct AvInfo {
    base_width: u32,
    base_height: u32,
    max_width: u32,
    max_height: u32,
    aspect: f32,
    fps: f64,
    sample_rate: f64,
}

#[repr(C)]
struct DiskControl {
    set_eject: extern "C" fn(bool) -> bool,
    get_eject: extern "C" fn() -> bool,
    get_index: extern "C" fn() -> u32,
    set_index: extern "C" fn(u32) -> bool,
    get_num: extern "C" fn() -> u32,
    replace: extern "C" fn(u32, *const GameInfo) -> bool,
    add: extern "C" fn() -> bool,
    set_initial: Option<extern "C" fn(u32, *const c_char) -> bool>,
    get_path: extern "C" fn(u32, *mut c_char, usize) -> bool,
    get_label: extern "C" fn(u32, *mut c_char, usize) -> bool,
}

static CONTROL: DiskControl = DiskControl {
    set_eject,
    get_eject,
    get_index,
    set_index,
    get_num,
    replace,
    add,
    set_initial: None,
    get_path,
    get_label,
};

struct State {
    environment: Option<Environment>,
    video: Option<Video>,
    images: Vec<String>,
    index: [usize; 2],
    /// Copy in each drive; `None`: ejected.
    drives: [Option<PathBuf>; 2],
}

static STATE: Mutex<State> = Mutex::new(State {
    environment: None,
    video: None,
    images: Vec::new(),
    index: [0, 0],
    drives: [None, None],
});

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// # Safety
/// `text` is null or a NUL-terminated string.
unsafe fn string(text: *const c_char) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: not null, and NUL-terminated by the caller's contract.
    Some(
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned(),
    )
}

impl State {
    fn ask(&self, command: u32, data: *mut c_void) -> bool {
        self.environment.is_some_and(|ask| ask(command, data))
    }

    /// The drive that the disk control serves: option `applewin_disk_control_drive`.
    fn active(&self) -> usize {
        let mut variable = Variable {
            key: c"applewin_disk_control_drive".as_ptr(),
            value: std::ptr::null(),
        };
        if !self.ask(15, (&raw mut variable).cast()) {
            return 0;
        }
        // SAFETY: the frontend answers null or a NUL-terminated string.
        let value = unsafe { string(variable.value) };
        usize::from(value.as_deref() == Some("Drive 2"))
    }

    /// The disk is used from a copy in the save folder, made once.
    fn insert(&mut self, drive: usize, path: &str) -> bool {
        let mut saves: *const c_char = std::ptr::null();
        if !self.ask(31, (&raw mut saves).cast()) {
            return false;
        }
        // SAFETY: the frontend answers null or a NUL-terminated string.
        let Some(saves) = (unsafe { string(saves) }) else {
            return false;
        };
        let copy = Path::new(&saves).join(unique_copy_name(path));
        if !copy.exists() && fs::copy(path, &copy).is_err() {
            return false;
        }
        self.drives[drive] = Some(copy);
        true
    }
}

fn file_name_of(path: &str) -> &str {
    path.rfind('/').map_or(path, |at| &path[at + 1..])
}

fn parent_of(path: &str) -> &str {
    path.rfind('/').map_or("", |at| &path[..at])
}

fn unique_copy_name(path: &str) -> String {
    let hash = path.bytes().fold(1_469_598_103_934_665_603_u64, |hash, b| {
        (hash ^ u64::from(b)).wrapping_mul(1_099_511_628_211)
    });
    let name = file_name_of(path);
    let (stem, extension) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    format!("{stem}-{:08x}{extension}", hash >> 32)
}

extern "C" fn set_eject(ejected: bool) -> bool {
    let mut state = state();
    let drive = state.active();
    if ejected {
        state.drives[drive] = None;
        return true;
    }
    if state.drives[drive].is_some() {
        return true;
    }
    let Some(path) = state.images.get(state.index[drive]).cloned() else {
        return false;
    };
    state.insert(drive, &path)
}

extern "C" fn get_eject() -> bool {
    let state = state();
    state.drives[state.active()].is_none()
}

extern "C" fn get_index() -> u32 {
    let state = state();
    state.index[state.active()] as u32
}

extern "C" fn set_index(index: u32) -> bool {
    let mut state = state();
    let drive = state.active();
    if state.drives[drive].is_some() {
        return false;
    }
    state.index[drive] = index as usize;
    true
}

extern "C" fn get_num() -> u32 {
    state().images.len() as u32
}

extern "C" fn replace(index: u32, info: *const GameInfo) -> bool {
    // SAFETY: the frontend gives null or a valid `retro_game_info`.
    let Some(info) = (unsafe { info.as_ref() }) else {
        return false;
    };
    // SAFETY: `path` is null or NUL-terminated.
    let (Some(path), mut state) = (unsafe { string(info.path) }, state()) else {
        return false;
    };
    let Some(image) = state.images.get_mut(index as usize) else {
        return false;
    };
    *image = path;
    true
}

extern "C" fn add() -> bool {
    state().images.push(String::new());
    true
}

extern "C" fn get_path(index: u32, out: *mut c_char, len: usize) -> bool {
    let state = state();
    let Some(path) = state.images.get(index as usize).filter(|p| !p.is_empty()) else {
        return false;
    };
    let Ok(path) = CString::new(path.as_str()) else {
        return false;
    };
    let bytes = path.as_bytes_with_nul();
    if bytes.len() > len {
        return false;
    }
    // SAFETY: `out` holds `len` bytes, at least as many as `bytes`.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out.cast(), bytes.len()) };
    true
}

extern "C" fn get_label(_index: u32, _out: *mut c_char, _len: usize) -> bool {
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn retro_set_environment(environment: Environment) {
    state().environment = Some(environment);
    let variables = [
        Variable {
            key: c"applewin_disk_control_drive".as_ptr(),
            value: c"Disk control drive; Drive 1|Drive 2".as_ptr(),
        },
        Variable {
            key: std::ptr::null(),
            value: std::ptr::null(),
        },
    ];
    environment(16, variables.as_ptr().cast_mut().cast());
}

#[unsafe(no_mangle)]
pub extern "C" fn retro_init() {
    let environment = {
        let mut state = state();
        state.images.clear();
        state.index = [0, 0];
        state.drives = [None, None];
        state.environment
    };
    if let Some(environment) = environment {
        environment(58, (&raw const CONTROL).cast_mut().cast());
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn retro_load_game(info: *const GameInfo) -> bool {
    // SAFETY: the frontend gives a valid `retro_game_info` with a NUL-terminated path.
    let Some(path) = (unsafe { info.as_ref().and_then(|info| string(info.path)) }) else {
        return false;
    };
    let images = if path.ends_with(".m3u") {
        let Ok(list) = fs::read_to_string(&path) else {
            return false;
        };
        list.lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|line| {
                let line = line.split('|').next().unwrap_or(line);
                if Path::new(line).is_absolute() {
                    line.to_owned()
                } else {
                    format!("{}/{line}", parent_of(&path))
                }
            })
            .collect()
    } else {
        vec![path]
    };
    let mut state = state();
    state.images = images;
    let Some(first) = state.images.first().cloned() else {
        return false;
    };
    state.insert(0, &first)
}

#[unsafe(no_mangle)]
pub extern "C" fn retro_unload_game() {
    state().drives = [None, None];
}

#[unsafe(no_mangle)]
pub extern "C" fn retro_run() {
    static FRAME: [u16; 16 * 16] = [0; 16 * 16];
    let video = {
        let state = state();
        for copy in state.drives.iter().flatten() {
            if let Ok(mut file) = fs::OpenOptions::new().write(true).open(copy) {
                let _ = file.write_all(b"S");
            }
        }
        state.video
    };
    if let Some(video) = video {
        video(FRAME.as_ptr().cast(), 16, 16, 32);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn retro_get_system_info(info: *mut SystemInfo) {
    // SAFETY: the frontend gives a `retro_system_info` to fill.
    unsafe {
        info.write(SystemInfo {
            name: c"Apple-like".as_ptr(),
            version: c"1".as_ptr(),
            extensions: c"dsk|m3u".as_ptr(),
            need_fullpath: true,
            block_extract: false,
        });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn retro_get_system_av_info(info: *mut AvInfo) {
    // SAFETY: the frontend gives a `retro_system_av_info` to fill.
    unsafe {
        info.write(AvInfo {
            base_width: 16,
            base_height: 16,
            max_width: 16,
            max_height: 16,
            aspect: 1.0,
            fps: 60.0,
            sample_rate: 44100.0,
        });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn retro_set_video_refresh(video: Video) {
    state().video = Some(video);
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_set_audio_sample(_callback: *const c_void) {}
#[unsafe(no_mangle)]
pub extern "C" fn retro_set_audio_sample_batch(_callback: *const c_void) {}
#[unsafe(no_mangle)]
pub extern "C" fn retro_set_input_poll(_callback: *const c_void) {}
#[unsafe(no_mangle)]
pub extern "C" fn retro_set_input_state(_callback: *const c_void) {}
#[unsafe(no_mangle)]
pub extern "C" fn retro_set_controller_port_device(_port: u32, _device: u32) {}
#[unsafe(no_mangle)]
pub extern "C" fn retro_api_version() -> u32 {
    1
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_deinit() {}
#[unsafe(no_mangle)]
pub extern "C" fn retro_load_game_special(
    _kind: u32,
    _info: *const GameInfo,
    _count: usize,
) -> bool {
    false
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_reset() {}
#[unsafe(no_mangle)]
pub extern "C" fn retro_serialize_size() -> usize {
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_serialize(_data: *mut c_void, _size: usize) -> bool {
    false
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_unserialize(_data: *const c_void, _size: usize) -> bool {
    false
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_cheat_reset() {}
#[unsafe(no_mangle)]
pub extern "C" fn retro_cheat_set(_index: u32, _enabled: bool, _code: *const c_char) {}
#[unsafe(no_mangle)]
pub extern "C" fn retro_get_region() -> u32 {
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_get_memory_data(_id: u32) -> *mut c_void {
    std::ptr::null_mut()
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_get_memory_size(_id: u32) -> usize {
    0
}
