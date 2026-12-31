//! Small local log for diagnosing downloads. Links are written without their query
//! strings because share tokens and signatures live there.
use std::{
    fs::{File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, OnceLock},
};

const LIMIT: u64 = 2 * 1024 * 1024;
static LOG: OnceLock<Mutex<File>> = OnceLock::new();

pub fn directory(root: &Path) -> PathBuf {
    root.join("logs")
}

pub fn init(root: &Path) {
    let dir = directory(root);
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join("framefetch.log");
    if path.metadata().is_ok_and(|m| m.len() > LIMIT) {
        let _ = std::fs::rename(&path, dir.join("framefetch.old.log"));
    }
    if let Ok(file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = LOG.set(Mutex::new(file));
    }
}

fn redact(message: &str) -> String {
    static QUERY: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r#"(https?://[^\s?"']+)\?[^\s"']*"#).expect("valid pattern"));
    QUERY.replace_all(message, "$1?…").into_owned()
}

pub fn write(message: impl AsRef<str>) {
    let line = redact(message.as_ref());
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    #[cfg(debug_assertions)]
    eprintln!("{stamp} {line}");
    if let Some(file) = LOG.get() {
        let mut file = file.lock().unwrap_or_else(|e| e.into_inner());
        let _ = writeln!(file, "{stamp} {line}");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn share_tokens_never_reach_the_log() {
        let line = super::redact("fail https://www.xiaohongshu.com/explore/1?xsec_token=SECRET next");
        assert_eq!(line, "fail https://www.xiaohongshu.com/explore/1?… next");
    }
}
