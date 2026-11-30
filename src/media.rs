use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use objc2_foundation::NSBundle;

const VIDEO_EXT: [&str; 3] = ["mp4", "mov", "m4v"];
const IMAGE_EXT: [&str; 4] = ["jpg", "jpeg", "png", "heic"];

fn has_ext(path: &Path, exts: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| exts.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn is_video(path: &Path) -> bool {
    has_ext(path, &VIDEO_EXT)
}

pub fn is_image(path: &Path) -> bool {
    has_ext(path, &IMAGE_EXT)
}

fn is_media(path: &Path) -> bool {
    is_video(path) || is_image(path)
}

fn builtin_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(res) = NSBundle::mainBundle().resourcePath() {
        dirs.push(PathBuf::from(res.to_string()).join("media"));
    }
    if cfg!(debug_assertions) {
        dirs.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/media"));
    }
    dirs
}

fn files_in(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = dirs
        .iter()
        .filter_map(|d| fs::read_dir(d).ok())
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| is_media(p))
        .collect();
    files.sort();
    files.dedup();
    files
}

pub fn builtin() -> Vec<PathBuf> {
    files_in(&builtin_dirs())
}

pub fn custom(path: &Path) -> Vec<PathBuf> {
    if path.is_dir() {
        files_in(&[path.to_path_buf()])
    } else if path.is_file() && is_media(path) {
        vec![path.to_path_buf()]
    } else {
        Vec::new()
    }
}

pub fn resolve(background: Option<&Path>) -> Vec<PathBuf> {
    let files = background.map(custom).unwrap_or_default();
    if files.is_empty() { builtin() } else { files }
}

pub fn shuffle(v: &mut [PathBuf]) {
    let mut seed = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1)
        | 1;
    for i in (1..v.len()).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        v.swap(i, (seed % (i as u64 + 1)) as usize);
    }
}
