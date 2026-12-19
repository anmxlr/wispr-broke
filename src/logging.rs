use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

pub fn directory() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(crate::data_dir::DIRECTORY)
        .join("logs")
}

pub fn error(message: &str) {
    let directory = directory();
    if fs::create_dir_all(&directory).is_err() {
        return;
    }
    let path = directory.join("wispr-broke.log");
    if fs::metadata(&path).is_ok_and(|file| file.len() > 1024 * 1024) {
        let _ = fs::rename(&path, directory.join("wispr-broke.previous.log"));
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let _ = writeln!(file, "[{time}] {message}");
    }
}
