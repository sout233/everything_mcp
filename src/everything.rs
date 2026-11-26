//! minimal, runtime-loaded bindings for the Everything SDK (IPC).
//!
//! the whole search index lives inside the running `Everything.exe` process.
//! `Everything64.dll` is only a thin IPC client, so we can load it at runtime
//! and talk to the already-running Everything instance without spawning
//! anything ourselves.
//!
//! reference: <https://www.voidtools.com/support/everything/sdk/>

#![cfg(windows)]

use std::ffi::{c_void, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

// ---------------------------------------------------------------------------
// Win32 (kept local so the crate has no extra dependencies)
// ---------------------------------------------------------------------------

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut c_void;
    fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *mut c_void;
    fn FreeLibrary(h_lib_module: *mut c_void) -> i32;
}

// ---------------------------------------------------------------------------
// Everything SDK constants
// ---------------------------------------------------------------------------

const EVERYTHING_REQUEST_FILE_NAME: u32 = 0x0000_0001;
const EVERYTHING_REQUEST_PATH: u32 = 0x0000_0002;
const EVERYTHING_REQUEST_SIZE: u32 = 0x0000_0010;
const EVERYTHING_REQUEST_DATE_MODIFIED: u32 = 0x0000_0040;

const REQUEST_FLAGS: u32 = EVERYTHING_REQUEST_FILE_NAME
    | EVERYTHING_REQUEST_PATH
    | EVERYTHING_REQUEST_SIZE
    | EVERYTHING_REQUEST_DATE_MODIFIED;

const EVERYTHING_ERROR_IPC: u32 = 2;

/// sort codes from `Everything.h`
pub mod sort {
    pub const NAME_ASCENDING: u32 = 1;
    pub const NAME_DESCENDING: u32 = 2;
    pub const PATH_ASCENDING: u32 = 3;
    pub const PATH_DESCENDING: u32 = 4;
    pub const SIZE_ASCENDING: u32 = 5;
    pub const SIZE_DESCENDING: u32 = 6;
    pub const EXTENSION_ASCENDING: u32 = 7;
    pub const EXTENSION_DESCENDING: u32 = 8;
    pub const DATE_CREATED_ASCENDING: u32 = 11;
    pub const DATE_CREATED_DESCENDING: u32 = 12;
    pub const DATE_MODIFIED_ASCENDING: u32 = 13;
    pub const DATE_MODIFIED_DESCENDING: u32 = 14;
}

// ---------------------------------------------------------------------------
// FFI types
// ---------------------------------------------------------------------------

type FnSetWideStr = unsafe extern "system" fn(*const u16);
type FnSetBool = unsafe extern "system" fn(i32);
type FnSetDword = unsafe extern "system" fn(u32);
type FnQuery = unsafe extern "system" fn(i32) -> i32;
type FnVoid = unsafe extern "system" fn();

type FnDwordVoid = unsafe extern "system" fn() -> u32;
type FnResultWideStr = unsafe extern "system" fn(u32) -> *const u16;
type FnResultSize = unsafe extern "system" fn(u32, *mut i64) -> i32;
type FnResultFileTime = unsafe extern "system" fn(u32, *mut FileTime) -> i32;

type FnIsResult = unsafe extern "system" fn(u32) -> i32;
type FnIsDbLoaded = unsafe extern "system" fn() -> i32;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct FileTime {
    dw_low_date_time: u32,
    dw_high_date_time: u32,
}

impl FileTime {
    fn to_u64(self) -> u64 {
        ((self.dw_high_date_time as u64) << 32) | self.dw_low_date_time as u64
    }
}

// ---------------------------------------------------------------------------
// Loaded library
// ---------------------------------------------------------------------------

struct Everything {
    module: *mut c_void,
    dll_path: PathBuf,
    reset: FnVoid,
    set_search: FnSetWideStr,
    set_request_flags: FnSetDword,
    set_match_path: FnSetBool,
    set_match_case: FnSetBool,
    set_match_whole_word: FnSetBool,
    set_regex: FnSetBool,
    set_max: FnSetDword,
    set_offset: FnSetDword,
    set_sort: FnSetDword,
    query: FnQuery,
    get_num_results: FnDwordVoid,
    get_tot_results: FnDwordVoid,
    get_tot_file_results: FnDwordVoid,
    get_tot_folder_results: FnDwordVoid,
    is_folder_result: FnIsResult,
    is_file_result: FnIsResult,
    is_volume_result: FnIsResult,
    get_result_file_name: FnResultWideStr,
    get_result_path: FnResultWideStr,
    get_result_size: FnResultSize,
    get_result_date_modified: FnResultFileTime,
    get_last_error: FnDwordVoid,
    get_major_version: Option<FnDwordVoid>,
    get_minor_version: Option<FnDwordVoid>,
    is_db_loaded: Option<FnIsDbLoaded>,
}

// SAFETY: the Everything SDK keeps process-wide query state, so every call
// that touches it is serialized through `QUERY_LOCK`
unsafe impl Send for Everything {}
unsafe impl Sync for Everything {}

impl Drop for Everything {
    fn drop(&mut self) {
        if !self.module.is_null() {
            unsafe { FreeLibrary(self.module) };
        }
    }
}

static API: OnceLock<Result<Everything, String>> = OnceLock::new();
static QUERY_LOCK: Mutex<()> = Mutex::new(());

/// load (once) and return the Everything API handle
fn api() -> Result<&'static Everything, String> {
    API.get_or_init(Everything::load)
        .as_ref()
        .map_err(|e| e.clone())
}

#[cfg(target_arch = "x86_64")]
const DLL_NAME: &str = "Everything64.dll";
#[cfg(target_arch = "aarch64")]
const DLL_NAME: &str = "EverythingARM64.dll";
#[cfg(target_arch = "x86")]
const DLL_NAME: &str = "Everything32.dll";

#[cfg(target_arch = "x86_64")]
const DLL_BYTES: &[u8] = include_bytes!("../sdk/Everything64.dll");
#[cfg(target_arch = "aarch64")]
const DLL_BYTES: &[u8] = include_bytes!("../sdk/EverythingARM64.dll");
#[cfg(target_arch = "x86")]
const DLL_BYTES: &[u8] = include_bytes!("../sdk/Everything32.dll");

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

impl Everything {
    fn load() -> Result<Self, String> {
        let (module, dll_path) = load_module()?;

        unsafe {
            let get = |name: &str| -> Option<*const c_void> {
                let c_name = std::ffi::CString::new(name).ok()?;
                let addr = GetProcAddress(module, c_name.as_ptr() as *const u8);
                (!addr.is_null()).then_some(addr)
            };

            let req = |name: &str| -> Result<*const c_void, String> {
                get(name).ok_or_else(|| format!("Everything DLL 缺少导出函数: {name}"))
            };

            macro_rules! f {
                ($name:expr, $ty:ty) => {
                    std::mem::transmute::<*const c_void, $ty>(req($name)?)
                };
            }

            macro_rules! f_opt {
                ($name:expr, $ty:ty) => {
                    get($name).map(|ptr| std::mem::transmute::<*const c_void, $ty>(ptr))
                };
            }

            Ok(Self {
                module,
                dll_path,
                reset: f!("Everything_Reset", FnVoid),
                set_search: f!("Everything_SetSearchW", FnSetWideStr),
                set_request_flags: f!("Everything_SetRequestFlags", FnSetDword),
                set_match_path: f!("Everything_SetMatchPath", FnSetBool),
                set_match_case: f!("Everything_SetMatchCase", FnSetBool),
                set_match_whole_word: f!("Everything_SetMatchWholeWord", FnSetBool),
                set_regex: f!("Everything_SetRegex", FnSetBool),
                set_max: f!("Everything_SetMax", FnSetDword),
                set_offset: f!("Everything_SetOffset", FnSetDword),
                set_sort: f!("Everything_SetSort", FnSetDword),
                query: f!("Everything_QueryW", FnQuery),
                get_num_results: f!("Everything_GetNumResults", FnDwordVoid),
                get_tot_results: f!("Everything_GetTotResults", FnDwordVoid),
                get_tot_file_results: f!("Everything_GetTotFileResults", FnDwordVoid),
                get_tot_folder_results: f!("Everything_GetTotFolderResults", FnDwordVoid),
                is_folder_result: f!("Everything_IsFolderResult", FnIsResult),
                is_file_result: f!("Everything_IsFileResult", FnIsResult),
                is_volume_result: f!("Everything_IsVolumeResult", FnIsResult),
                get_result_file_name: f!("Everything_GetResultFileNameW", FnResultWideStr),
                get_result_path: f!("Everything_GetResultPathW", FnResultWideStr),
                get_result_size: f!("Everything_GetResultSize", FnResultSize),
                get_result_date_modified: f!("Everything_GetResultDateModified", FnResultFileTime),
                get_last_error: f!("Everything_GetLastError", FnDwordVoid),
                get_major_version: f_opt!("Everything_GetMajorVersion", FnDwordVoid),
                get_minor_version: f_opt!("Everything_GetMinorVersion", FnDwordVoid),
                is_db_loaded: f_opt!("Everything_IsDBLoaded", FnIsDbLoaded),
            })
        }
    }
}

fn load_module() -> Result<(*mut c_void, PathBuf), String> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Ok(custom) = std::env::var("EVERYTHING_MCP_DLL") {
        if !custom.is_empty() {
            candidates.push(PathBuf::from(custom));
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(DLL_NAME));
        }
    }

    // dev convenience, `cargo run` picks the DLL straight from the repo
    candidates.push(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("sdk")
            .join(DLL_NAME),
    );

    candidates.push(PathBuf::from(DLL_NAME));

    for path in &candidates {
        if !path.exists() {
            continue;
        }

        let handle = unsafe { LoadLibraryW(wide(path).as_ptr()) };
        if !handle.is_null() {
            tracing::info!(dll = %path.display(), "loaded Everything SDK dll");
            return Ok((handle, path.clone()));
        }
    }

    // nothing on disk, drop the embedded copy into a writable per-user dir
    let extracted = extract_embedded_dll()?;
    let handle = unsafe { LoadLibraryW(wide(&extracted).as_ptr()) };
    if handle.is_null() {
        return Err(format!(
            "加载 {} 失败 (系统错误 {})。请确认程序与 Everything 的架构一致 (64 位/32 位)。",
            extracted.display(),
            std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
        ));
    }
    tracing::info!(dll = %extracted.display(), "extracted and loaded embedded Everything SDK dll");
    Ok((handle, extracted))
}

fn extract_embedded_dll() -> Result<PathBuf, String> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);

    let dir = base.join("everything-mcp");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建目录 {} 失败: {e}", dir.display()))?;

    let path = dir.join(DLL_NAME);
    let needs_write = match std::fs::read(&path) {
        Ok(existing) => existing != DLL_BYTES,
        Err(_) => true,
    };

    if needs_write {
        std::fs::write(&path, DLL_BYTES)
            .map_err(|e| format!("释放内置 DLL 到 {} 失败: {e}", path.display()))?;
    }

    Ok(path)
}

// ---------------------------------------------------------------------------
// Queries
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct QueryOptions {
    pub query: String,
    pub max_results: u32,
    pub offset: u32,
    pub sort: Option<u32>,
    pub match_path: bool,
    pub match_case: bool,
    pub match_whole_word: bool,
    pub regex: bool,
}

impl Default for QueryOptions {
    fn default() -> Self {
        Self {
            query: String::new(),
            max_results: 100,
            offset: 0,
            sort: None,
            match_path: false,
            match_case: false,
            match_whole_word: false,
            regex: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Item {
    pub name: String,
    pub path: String,
    pub full_path: String,
    pub size: u64,
    pub is_dir: bool,
    /// unix timestamp in seconds (UTC)
    pub modified: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct QueryResult {
    pub total: u32,
    /// only reported by Everything 1.5+, `None` on 1.4 where the IPC reply
    /// leaves the file/folder split at zero
    pub total_files: Option<u32>,
    pub total_folders: Option<u32>,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone)]
pub struct CountResult {
    pub total: u32,
    pub total_files: Option<u32>,
    pub total_folders: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct Status {
    pub dll_path: PathBuf,
    pub version: Option<(u32, u32)>,
    pub db_loaded: Option<bool>,
    pub total_items: u32,
}

pub fn query(options: &QueryOptions) -> Result<QueryResult, String> {
    let api = api()?;
    let _guard = QUERY_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());

    let search = wide(&options.query);

    unsafe {
        // reset first, match flags / sort / limits are sticky process state
        (api.reset)();
        (api.set_request_flags)(REQUEST_FLAGS);
        (api.set_search)(search.as_ptr());
        (api.set_match_path)(options.match_path as i32);
        (api.set_match_case)(options.match_case as i32);
        (api.set_match_whole_word)(options.match_whole_word as i32);
        (api.set_regex)(options.regex as i32);
        (api.set_offset)(options.offset);
        (api.set_max)(options.max_results.max(1));

        if let Some(sort) = options.sort {
            (api.set_sort)(sort);
        }

        let ok = (api.query)(1);
        if ok == 0 {
            let code = (api.get_last_error)();
            return Err(match code {
                EVERYTHING_ERROR_IPC => "无法连接到 Everything。请确认 Everything 正在后台运行；\
                                         如果它以管理员身份运行，本服务也必须以管理员身份运行。"
                    .to_string(),
                other => format!("Everything 查询失败，错误码 {other}"),
            });
        }

        let total = (api.get_tot_results)();
        let num = (api.get_num_results)();
        let raw_files = (api.get_tot_file_results)();
        let raw_folders = (api.get_tot_folder_results)();

        let (total_files, total_folders) = split_totals(total, raw_files, raw_folders);

        let mut items = Vec::with_capacity(num as usize);

        for index in 0..num {
            let name = wide_to_string((api.get_result_file_name)(index));
            let parent = wide_to_string((api.get_result_path)(index));

            let is_volume = (api.is_volume_result)(index) != 0;
            let is_dir = (api.is_folder_result)(index) != 0 || is_volume;

            let mut size: i64 = 0;
            if (api.is_file_result)(index) != 0 {
                (api.get_result_size)(index, &mut size);
            }

            let mut file_time = FileTime::default();
            let mut modified = None;
            if (api.get_result_date_modified)(index, &mut file_time) != 0 {
                modified = filetime_to_unix(file_time.to_u64());
            }

            items.push(Item {
                full_path: join_path(&parent, &name),
                name,
                path: parent,
                size: size.max(0) as u64,
                is_dir,
                modified,
            });
        }

        Ok(QueryResult {
            total,
            total_files,
            total_folders,
            items,
        })
    }
}

/// cheap "how many matches" query, no per-result metadata is read
pub fn count(options: &QueryOptions) -> Result<CountResult, String> {
    let api = api()?;
    let _guard = QUERY_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());

    let search = wide(&options.query);

    unsafe {
        (api.reset)();
        (api.set_search)(search.as_ptr());
        (api.set_match_path)(options.match_path as i32);
        (api.set_match_case)(options.match_case as i32);
        (api.set_match_whole_word)(options.match_whole_word as i32);
        (api.set_regex)(options.regex as i32);
        (api.set_max)(0);

        let ok = (api.query)(1);
        if ok == 0 {
            let code = (api.get_last_error)();
            return Err(match code {
                EVERYTHING_ERROR_IPC => {
                    "无法连接到 Everything。请确认 Everything 正在后台运行。".to_string()
                }
                other => format!("Everything 查询失败，错误码 {other}"),
            });
        }

        let total = (api.get_tot_results)();
        let raw_files = (api.get_tot_file_results)();
        let raw_folders = (api.get_tot_folder_results)();

        let (total_files, total_folders) = split_totals(total, raw_files, raw_folders);

        Ok(CountResult {
            total,
            total_files,
            total_folders,
        })
    }
}

/// Everything 1.4 never fills the file/folder split in the IPC reply, so a
/// non-empty result set with a zero split means "unknown"
fn split_totals(total: u32, files: u32, folders: u32) -> (Option<u32>, Option<u32>) {
    if total > 0 && files == 0 && folders == 0 {
        (None, None)
    } else {
        (Some(files), Some(folders))
    }
}

pub fn status() -> Result<Status, String> {
    let api = api()?;
    let counted = count(&QueryOptions::default())?;

    let version = match (api.get_major_version, api.get_minor_version) {
        (Some(major), Some(minor)) => {
            let major = unsafe { major() };
            let minor = unsafe { minor() };
            Some((major, minor))
        }
        _ => None,
    };

    let db_loaded = api.is_db_loaded.map(|f| unsafe { f() != 0 });

    Ok(Status {
        dll_path: api.dll_path.clone(),
        version,
        db_loaded,
        total_items: counted.total,
    })
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

unsafe fn wide_to_string(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }

    let mut len = 0usize;
    // everything returns NUL-terminated strings, cap the scan to avoid runaway reads
    while *ptr.add(len) != 0 && len < 32_768 {
        len += 1;
    }

    let slice = std::slice::from_raw_parts(ptr, len);
    String::from_utf16_lossy(slice)
}

fn join_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_string()
    } else if parent.ends_with('\\') {
        format!("{parent}{name}")
    } else {
        format!("{parent}\\{name}")
    }
}

fn filetime_to_unix(filetime: u64) -> Option<i64> {
    const EPOCH_DIFFERENCE: u64 = 116_444_736_000_000_000;
    if filetime == 0 || filetime < EPOCH_DIFFERENCE {
        return None;
    }
    Some(((filetime - EPOCH_DIFFERENCE) / 10_000_000) as i64)
}

/// `YYYY-MM-DD HH:MM:SSZ` from a unix timestamp, without pulling in `chrono`
pub fn format_unix_utc(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let seconds_of_day = seconds.rem_euclid(86_400);

    let (year, month, day) = civil_from_days(days);

    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}Z",
        seconds_of_day / 3600,
        (seconds_of_day % 3600) / 60,
        seconds_of_day % 60
    )
}

/// Howard Hinnant's `civil_from_days`
fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097; // [0, 146096]
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365; // [0, 399]
    let year = year_of_era + era * 400;

    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100); // [0, 365]
    let mp = (5 * day_of_year + 2) / 153; // [0, 11]
    let day = (day_of_year - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]

    (if month <= 2 { year + 1 } else { year }, month, day)
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

    if bytes < 1024 {
        return format!("{bytes} B");
    }

    let mut value = bytes as f64;
    let mut unit = 0usize;

    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }

    format!("{value:.1} {}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates_roundtrip() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_000), (2022, 1, 8));
        assert_eq!(format_unix_utc(0), "1970-01-01 00:00:00Z");
    }

    #[test]
    fn human_size_formats() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1024), "1.0 KB");
        assert_eq!(human_size(1024 * 1024 * 3 / 2), "1.5 MB");
    }
}
