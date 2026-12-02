use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use objc2_foundation::NSBundle;

const VIDEO_EXT: [&str; 3] = ["mp4", "mov", "m4v"];
const IMAGE_EXT: [&str; 4] = ["jpg", "jpeg", "png", "heic"];
/// Subfolders of a custom background folder are scanned this deep, so a
/// `Photos/2026/June`-style layout works without walking someone's home dir.
const MAX_DEPTH: u32 = 3;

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

fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        // Symlinked folders are not followed, to stay out of trouble.
        if file_type.is_dir() {
            walk(&path, depth + 1, out);
        } else if file_type.is_file() && is_media(&path) {
            out.push(path);
        }
    }
}

fn files_in(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for dir in dirs {
        walk(dir, 1, &mut files);
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn path(p: &str) -> PathBuf {
        PathBuf::from(p)
    }

    #[test]
    fn extension_detection() {
        assert!(is_image(&path("/x/a.JPG")));
        assert!(is_image(&path("/x/a.jpeg")));
        assert!(is_image(&path("/x/a.png")));
        assert!(is_image(&path("/x/a.HEIC")));
        assert!(is_video(&path("/x/a.mov")));
        assert!(is_video(&path("/x/a.MP4")));
        assert!(!is_image(&path("/x/a.txt")));
        assert!(!is_video(&path("/x/a.jpg")));
        assert!(!is_media(&path("/x/noext")));
        // Only the final extension counts.
        assert!(is_video(&path("/x/clip.mp4.txt.mp4")));
        assert!(!is_video(&path("/x/clip.mp4.txt")));
    }

    #[test]
    fn recursive_scan_finds_nested_media_only() {
        let dir = std::env::temp_dir().join(format!("pawse-test-{}", std::process::id()));
        let deep = dir.join("nested").join("deeper"); // depth 3: still scanned
        let too_deep = deep.join("deepest"); // depth 4: beyond MAX_DEPTH
        fs::create_dir_all(&deep).unwrap();
        fs::create_dir_all(&too_deep).unwrap();
        fs::write(dir.join("top.jpg"), b"").unwrap();
        fs::write(dir.join("ignore.txt"), b"").unwrap();
        fs::write(deep.join("mid.png"), b"").unwrap();
        fs::write(deep.join("skip.pdf"), b"").unwrap();
        fs::write(too_deep.join("buried.mov"), b"").unwrap(); // beyond MAX_DEPTH
        let files = custom(&dir);
        let names: Vec<_> = files
            .iter()
            .map(|f| f.file_name().unwrap().to_str().unwrap().to_string())
            .collect();
        assert_eq!(names, ["mid.png", "top.jpg"]); // sorted
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn shuffle_keeps_every_element() {
        let mut v: Vec<PathBuf> = (0..64).map(|i| path(&format!("/p/{i}.jpg"))).collect();
        let mut before = v.clone();
        before.sort();
        shuffle(&mut v);
        v.sort();
        assert_eq!(v, before); // a permutation, nothing lost or duplicated
    }

    #[test]
    fn shuffle_of_empty_and_single_is_a_noop() {
        let mut empty: Vec<PathBuf> = Vec::new();
        shuffle(&mut empty);
        assert!(empty.is_empty());
        let mut one = vec![path("/p/a.jpg")];
        shuffle(&mut one);
        assert_eq!(one, vec![path("/p/a.jpg")]);
    }
}
