use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::config;

pub const MAX_LOG_BYTES: u64 = 1_048_576;

static LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn lock() -> &'static Mutex<()> {
    LOG_LOCK.get_or_init(|| Mutex::new(()))
}

pub fn log_path() -> PathBuf {
    config::logs_dir().join("stream-hub.log")
}

pub fn info(component: &str, message: impl AsRef<str>) {
    append("INFO", component, message.as_ref());
}

pub fn warn(component: &str, message: impl AsRef<str>) {
    append("WARN", component, message.as_ref());
}

pub fn error(component: &str, message: impl AsRef<str>) {
    append("ERROR", component, message.as_ref());
}

pub fn append(level: &str, component: &str, message: &str) {
    let _ = append_with_limit(&log_path(), level, component, message, MAX_LOG_BYTES);
}

pub fn append_to(path: &Path, level: &str, component: &str, message: &str) -> std::io::Result<()> {
    append_with_limit(path, level, component, message, MAX_LOG_BYTES)
}

fn append_with_limit(
    path: &Path,
    level: &str,
    component: &str,
    message: &str,
    max_bytes: u64,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let _guard = lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    rotate_if_needed(path, max_bytes)?;
    let line = format!(
        "{} [{}] [{}] {}\n",
        timestamp(),
        sanitize(level),
        sanitize(component),
        sanitize(message)
    );
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(line.as_bytes())
}

fn rotate_if_needed(path: &Path, max_bytes: u64) -> std::io::Result<()> {
    let rotate = fs::metadata(path)
        .map(|metadata| metadata.len() >= max_bytes)
        .unwrap_or(false);
    if rotate {
        let previous = path.with_extension("log.old");
        let _ = fs::remove_file(&previous);
        fs::rename(path, previous)?;
    }
    Ok(())
}

fn timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    secs.to_string()
}

fn sanitize(value: &str) -> String {
    value.replace(['\n', '\r', '\t'], " ")
}

pub fn redact_cookie(value: &str) -> String {
    let len = value.trim().len();
    if len == 0 {
        "<empty>".into()
    } else {
        format!("<redacted len={len}>")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_to_writes_sanitized_line() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("logs/stream-hub.log");
        append_to(&path, "INFO", "test", "hello\nworld").unwrap();
        let body = fs::read_to_string(&path).unwrap();
        assert!(body.contains("[INFO] [test] hello world"));
        assert_eq!(body.lines().count(), 1);
    }

    #[test]
    fn append_rotates_when_limit_exceeded() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("stream-hub.log");
        append_with_limit(&path, "INFO", "test", "first", 8).unwrap();
        append_with_limit(&path, "INFO", "test", "second", 8).unwrap();
        let body = fs::read_to_string(&path).unwrap();
        assert!(body.contains("second"));
        assert!(!body.contains("first"));
        assert!(path.with_extension("log.old").exists());
    }

    #[test]
    fn redact_cookie_hides_value() {
        assert_eq!(redact_cookie("secret=abc"), "<redacted len=10>");
        assert_eq!(redact_cookie(""), "<empty>");
    }
}
