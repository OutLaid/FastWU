use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use chrono::Local;

const MAX_LOG_SIZE_BYTES: u64 = 5 * 1024 * 1024;

struct LoggerInner {
    log_path: PathBuf,
    old_path: PathBuf,
}

static LOGGER: OnceLock<Mutex<LoggerInner>> = OnceLock::new();

pub fn init(data_dir: &Path) {
    let _ = fs::create_dir_all(data_dir);
    let inner = LoggerInner {
        log_path: data_dir.join("fastwu.log"),
        old_path: data_dir.join("fastwu.log.old"),
    };
    let _ = LOGGER.set(Mutex::new(inner));
}

pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "Non-string panic payload".to_string()
        };

        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_else(|| "<unknown>".to_string());

        let current_thread = std::thread::current();
        let thread_name = current_thread.name().unwrap_or("<unnamed>");
        let backtrace = std::backtrace::Backtrace::force_capture();

        error(&format!(
            "PANIC on thread '{thread_name}' at {location}: {payload}\nBacktrace:\n{backtrace}"
        ));

        previous(info);
    }));
}

pub fn info(msg: &str) {
    write_line("INFO", msg);
}

pub fn warn(msg: &str) {
    write_line("WARN", msg);
}

pub fn error(msg: &str) {
    write_line("ERROR", msg);
}

#[allow(dead_code)]
pub fn debug(msg: &str) {
    write_line("DEBUG", msg);
}

pub fn log_file_path() -> Option<PathBuf> {
    LOGGER
        .get()
        .and_then(|lock| lock.lock().ok().map(|inner| inner.log_path.clone()))
}

pub fn read_tail_lines(max_lines: usize) -> String {
    let Some(path) = log_file_path() else {
        return String::new();
    };
    let Ok(contents) = fs::read_to_string(path) else {
        return String::new();
    };
    let lines: Vec<&str> = contents.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    sanitize_credentials(&lines[start..].join("\n"))
}

fn write_line(level: &str, msg: &str) {
    let Some(lock) = LOGGER.get() else {
        return;
    };
    let Ok(inner) = lock.lock() else {
        return;
    };

    rotate_if_needed(&inner);

    let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    let clean_msg = sanitize_credentials(msg);

    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&inner.log_path)
    {
        let _ = writeln!(file, "{timestamp} [{level}] {clean_msg}");
        let _ = file.flush();
    }
}

fn rotate_if_needed(inner: &LoggerInner) {
    let size = fs::metadata(&inner.log_path).map(|m| m.len()).unwrap_or(0);
    if size >= MAX_LOG_SIZE_BYTES {
        let _ = fs::remove_file(&inner.old_path);
        let _ = fs::rename(&inner.log_path, &inner.old_path);
    }
}

/// Redacts embedded credentials (`scheme://user:pass@host`) anywhere inside log lines.
pub fn sanitize_credentials(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut cursor = 0;

    while let Some(rel_scheme) = input[cursor..].find("://") {
        let auth_start = cursor + rel_scheme + 3;
        result.push_str(&input[cursor..auth_start]);

        let rest = &input[auth_start..];
        let auth_end = rest
            .find(|c: char| matches!(c, '/' | '?' | '#' | '"' | '\'' | '<' | '>') || c.is_whitespace())
            .unwrap_or(rest.len());
        let authority = &rest[..auth_end];

        if let Some(at_pos) = authority.rfind('@') {
            result.push_str("***@");
            result.push_str(&authority[at_pos + 1..]);
        } else {
            result.push_str(authority);
        }

        cursor = auth_start + auth_end;
    }

    result.push_str(&input[cursor..]);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_credentials_masks_proxy_passwords_in_logs() {
        let line = "Using proxy http://admin:secret@10.0.0.2:3128 and socks5://tok@host:1080/ok";
        assert_eq!(
            sanitize_credentials(line),
            "Using proxy http://***@10.0.0.2:3128 and socks5://***@host:1080/ok"
        );
    }
}
