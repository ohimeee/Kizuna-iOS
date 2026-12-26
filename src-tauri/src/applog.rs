//! The app's own log file, `<data dir>/logs/kizuna.log`, so a problem on someone's phone can be
//! shared (More -> Data and storage -> Share logs) without adb. Errors and warnings are always
//! written; info lines only with the "Verbose logging" setting on. The file rolls over to
//! `kizuna.1.log` at 512 KB, so the two together stay under about 1 MB.
//!
//! Writers: Rust (the `log_*!` macros and a panic hook), the web UI (`log_append`: uncaught errors
//! and failure toasts) and Kotlin (KizunaNative's crash handler appends to the same file).
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const MAX_BYTES: u64 = 512 * 1024;
/// The setting that turns info lines on.
pub const VERBOSE_SETTING: &str = "verboseLogging";

static DIR: OnceLock<PathBuf> = OnceLock::new();
static VERBOSE: AtomicBool = AtomicBool::new(false);
static WRITE: Mutex<()> = Mutex::new(());
/// Repeat limit: per key, the window's start, lines written in it, and lines skipped.
static SEEN: Mutex<Option<HashMap<String, (Instant, u32, u32)>>> = Mutex::new(None);
const REPEAT_WINDOW: Duration = Duration::from_secs(60);
const REPEAT_MAX: u32 = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Error,
    Warn,
    Info,
}

impl Level {
    fn letter(self) -> char {
        match self {
            Level::Error => 'E',
            Level::Warn => 'W',
            Level::Info => 'I',
        }
    }

    pub fn parse(s: &str) -> Level {
        match s {
            "error" => Level::Error,
            "warn" => Level::Warn,
            _ => Level::Info,
        }
    }
}

/// Sets the log folder (first call wins: the app and a background job share one process) and
/// installs the panic hook.
pub fn init(data_dir: &Path, verbose: bool) {
    set_verbose(verbose);
    if DIR.set(data_dir.join("logs")).is_err() {
        return;
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let bt = std::backtrace::Backtrace::force_capture();
        write(Level::Error, "panic", &format!("thread '{}' {info}\n{bt}", thread.name().unwrap_or("?")));
        previous(info);
    }));
}

pub fn set_verbose(on: bool) {
    VERBOSE.store(on, Ordering::Relaxed);
}

pub fn verbose() -> bool {
    VERBOSE.load(Ordering::Relaxed)
}

fn current() -> Option<PathBuf> {
    DIR.get().map(|d| d.join("kizuna.log"))
}

fn rolled() -> Option<PathBuf> {
    DIR.get().map(|d| d.join("kizuna.1.log"))
}

/// What makes two lines "the same" for the repeat limit: the tag and the error at the end
/// ("cover for <title>: Source X is not installed" -> "Source X is not installed"), so one broken
/// source or a lost connection can't fill the file with a line per cover.
fn repeat_key(tag: &str, msg: &str) -> String {
    let last = msg.trim_end().lines().last().unwrap_or("");
    let tail = last.rsplit(": ").next().unwrap_or(last);
    format!("{tag}\u{1}{}", tail.chars().take(120).collect::<String>())
}

/// None = skip this line; Some(n) = write it, after `n` similar lines were skipped.
fn repeat_check(key: String) -> Option<u32> {
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let map = seen.get_or_insert_with(HashMap::new);
    let now = Instant::now();
    if map.len() > 500 {
        map.retain(|_, (start, _, _)| now.duration_since(*start) < REPEAT_WINDOW);
    }
    let entry = map.entry(key).or_insert((now, 0, 0));
    if now.duration_since(entry.0) >= REPEAT_WINDOW {
        let skipped = entry.2;
        *entry = (now, 1, 0);
        return Some(skipped);
    }
    if entry.1 >= REPEAT_MAX {
        entry.2 += 1;
        return None;
    }
    entry.1 += 1;
    Some(0)
}

/// Android: every line also goes to logcat (tag "Kizuna"), also in release builds, so phone
/// benchmarks can read timings over adb without a debuggable build.
#[cfg(target_os = "android")]
fn logcat(level: Level, tag: &str, msg: &str) {
    unsafe extern "C" {
        fn __android_log_write(prio: i32, tag: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i32;
    }
    // android/log.h: INFO 4, WARN 5, ERROR 6.
    let prio = match level {
        Level::Info => 4,
        Level::Warn => 5,
        _ => 6,
    };
    let text = std::ffi::CString::new(format!("[{tag}] {msg}").replace('\0', " ")).unwrap_or_default();
    unsafe {
        __android_log_write(prio, c"Kizuna".as_ptr(), text.as_ptr());
    }
}

/// One line (or a multi-line block) in the log; also printed to stderr (logcat in debug builds,
/// and in every build on Android through `logcat`).
pub fn write(level: Level, tag: &str, msg: &str) {
    #[cfg(target_os = "android")]
    logcat(level, tag, msg);
    #[cfg(not(target_os = "android"))]
    eprintln!("Kizuna [{tag}] {msg}");
    if level == Level::Info && !verbose() {
        return;
    }
    // Panics and crashes always go in.
    let skipped = if tag == "panic" { 0 } else {
        match repeat_check(repeat_key(tag, msg)) {
            Some(n) => n,
            None => return,
        }
    };
    let note = if skipped > 0 { format!("({skipped} similar lines skipped) ") } else { String::new() };
    let (Some(path), Some(old)) = (current(), rolled()) else { return };
    let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let _ = (|| -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        if std::fs::metadata(&path).map(|m| m.len() >= MAX_BYTES).unwrap_or(false) {
            std::fs::rename(&path, &old)?;
        }
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
        let at = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        writeln!(f, "{at} {} [{tag}] {note}{}", level.letter(), msg.trim_end())
    })();
}

/// Both files, oldest first, cut to the last `max` bytes (at a line start).
pub fn read(max: usize) -> String {
    let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut text = String::new();
    for p in [rolled(), current()].into_iter().flatten() {
        if let Ok(bytes) = std::fs::read(&p) {
            text.push_str(&String::from_utf8_lossy(&bytes));
        }
    }
    if text.len() > max {
        let mut cut = text.len() - max;
        while !text.is_char_boundary(cut) {
            cut += 1;
        }
        let rest = &text[cut..];
        let start = rest.find('\n').map(|i| i + 1).unwrap_or(0);
        text = rest[start..].to_string();
    }
    text
}

/// Size of both files in bytes.
pub fn size() -> u64 {
    [rolled(), current()].into_iter().flatten().filter_map(|p| std::fs::metadata(p).ok()).map(|m| m.len()).sum()
}

pub fn clear() {
    let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    for p in [rolled(), current()].into_iter().flatten() {
        let _ = std::fs::remove_file(p);
    }
}

#[macro_export]
macro_rules! log_error {
    ($tag:expr, $($arg:tt)*) => { $crate::applog::write($crate::applog::Level::Error, $tag, &format!($($arg)*)) };
}
#[macro_export]
macro_rules! log_warn {
    ($tag:expr, $($arg:tt)*) => { $crate::applog::write($crate::applog::Level::Warn, $tag, &format!($($arg)*)) };
}
#[macro_export]
macro_rules! log_info {
    ($tag:expr, $($arg:tt)*) => { $crate::applog::write($crate::applog::Level::Info, $tag, &format!($($arg)*)) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_filters_rolls_and_reads() {
        let dir = std::env::temp_dir().join(format!("kizuna-applog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        init(&dir, false);
        clear();
        write(Level::Info, "t", "hidden");
        write(Level::Warn, "t", "shown");
        assert!(!read(1 << 20).contains("hidden"));
        assert!(read(1 << 20).contains("W [t] shown"));
        set_verbose(true);
        write(Level::Info, "t", "now shown");
        assert!(read(1 << 20).contains("I [t] now shown"));
        // Repeats of one error are capped per minute.
        for i in 0..10 {
            write(Level::Warn, "w", &format!("cover for title {i}: Source 1 is not installed"));
        }
        assert_eq!(read(1 << 20).matches("Source 1 is not installed").count(), REPEAT_MAX as usize);
        // Roll over past the cap; the newest line survives and the tail cut starts at a line.
        for i in 0..600 {
            write(Level::Error, "t", &format!("{i}{}", "x".repeat(1000)));
        }
        write(Level::Error, "t", "last");
        assert!(dir.join("logs/kizuna.1.log").is_file());
        let tail = read(5000);
        assert!(tail.ends_with("E [t] last\n"));
        assert!(tail.len() <= 5000 && tail.starts_with("20"));
        clear();
        assert_eq!(size(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
