//! Minimal size-rotating log file writer for `tracing`.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_BYTES: u64 = 5 * 1024 * 1024;

pub struct RotatingFile {
    path: PathBuf,
    file: Mutex<Option<File>>,
}

impl RotatingFile {
    pub fn new(path: PathBuf) -> Self {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let file = OpenOptions::new().create(true).append(true).open(&path).ok();
        Self {
            path,
            file: Mutex::new(file),
        }
    }

    fn reopen(&self) -> Option<File> {
        if let Ok(meta) = std::fs::metadata(&self.path) {
            if meta.len() > MAX_BYTES {
                let backup = self.path.with_extension("log.1");
                let _ = std::fs::remove_file(&backup);
                let _ = std::fs::rename(&self.path, &backup);
            }
        }
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .ok()
    }
}

pub struct RotatingWriter {
    inner: std::sync::Arc<RotatingFile>,
}

impl io::Write for RotatingWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut guard = self.inner.file.lock().unwrap();
        if guard.is_none() {
            *guard = self.inner.reopen();
        }
        if let Some(file) = guard.as_mut() {
            file.write_all(buf)?;
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        if let Some(file) = self.inner.file.lock().unwrap().as_mut() {
            file.flush()?;
        }
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for RotatingFile {
    type Writer = RotatingWriter;
    fn make_writer(&'a self) -> Self::Writer {
        RotatingWriter {
            inner: std::sync::Arc::new(RotatingFile {
                path: self.path.clone(),
                file: Mutex::new(None),
            }),
        }
    }
}

/// Read the last `lines` lines of a log file (used by the GUI diagnostics view).
pub fn tail(path: &Path, lines: usize) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut all: Vec<&str> = text.lines().collect();
    if all.len() > lines {
        all = all.split_off(all.len() - lines);
    }
    all.into_iter().map(|s| s.to_string()).collect()
}
