//! Copies or moves photos to another folder in the background. Existing files
//! are never overwritten.

use crate::lang::tr;

use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use eframe::egui;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Copy,
    Move,
}

/// One photo to transfer: its index in the app and its path.
pub type Item = (usize, Arc<PathBuf>);

#[derive(Default, Clone)]
pub struct Progress {
    pub done: usize,
    pub finished: bool,
    /// Copies that were already in the destination, byte for byte.
    pub already_there: usize,
    /// Indexes of photos that no longer exist in the source folder.
    pub moved: Vec<usize>,
    pub errors: Vec<String>,
}

pub struct Transfer {
    pub mode: Mode,
    pub total: usize,
    pub destination: PathBuf,
    pub progress: Arc<Mutex<Progress>>,
    pub cancel: Arc<AtomicBool>,
}

impl Transfer {
    pub fn start(mode: Mode, items: Vec<Item>, destination: PathBuf, ctx: egui::Context) -> Self {
        let transfer = Self {
            mode,
            total: items.len(),
            destination: destination.clone(),
            progress: Arc::default(),
            cancel: Arc::default(),
        };
        let (progress, cancel) = (transfer.progress.clone(), transfer.cancel.clone());
        thread::spawn(move || {
            for (index, path) in items {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let result = transfer_one(mode, &path, &destination);
                let mut p = progress.lock().unwrap();
                match result {
                    Ok(new) => {
                        p.done += 1;
                        p.already_there += !new as usize;
                        if mode == Mode::Move {
                            p.moved.push(index);
                        }
                    }
                    Err(e) => {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        p.errors.push(format!("{name}: {e}"));
                    }
                }
                drop(p);
                ctx.request_repaint();
            }
            progress.lock().unwrap().finished = true;
            ctx.request_repaint();
        });
        transfer
    }
}

/// Whether both paths are the same folder, however they are written.
pub fn same_folder(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Returns false when an identical copy was already there.
fn transfer_one(mode: Mode, source: &Path, folder: &Path) -> io::Result<bool> {
    let Some(target) = free_target(mode, source, folder)? else {
        return Ok(false);
    };
    if mode == Mode::Copy {
        copy_whole(source, &target)?;
        return Ok(true);
    }
    match retry(|| fs::rename(source, &target)) {
        // Another drive: copy first, delete the original only afterwards.
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            copy_whole(source, &target)?;
            if !same_content(source, &target)? {
                return Err(io::Error::other(tr(
                    "copy differs from the original; original kept",
                    "kopia różni się od oryginału; oryginał został na miejscu",
                )));
            }
            retry(|| fs::remove_file(source)).map_err(|e| {
                io::Error::other(tr(
                    format!("copied, but the original could not be removed: {e}"),
                    format!("skopiowano, ale nie udało się usunąć oryginału: {e}"),
                ))
            })?;
        }
        other => other?,
    }
    Ok(true)
}

/// Copies under a temporary name first, so that an interrupted copy can never
/// be mistaken for a complete photo.
fn copy_whole(source: &Path, target: &Path) -> io::Result<()> {
    let mut partial = target.as_os_str().to_owned();
    partial.push(".part");
    let partial = PathBuf::from(partial);
    let result = fs::copy(source, &partial).and_then(|_| fs::rename(&partial, target));
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result
}

/// First unused name: `a.jpg`, `a (2).jpg`, ... For copies, `None` when one of
/// the taken names already holds the same photo.
fn free_target(mode: Mode, source: &Path, folder: &Path) -> io::Result<Option<PathBuf>> {
    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
    let extension = source.extension().unwrap_or_default().to_string_lossy();
    let mut target = folder.join(source.file_name().unwrap_or_default());
    let mut n = 2;
    while target.try_exists()? {
        if mode == Mode::Copy && same_content(source, &target)? {
            return Ok(None);
        }
        target = folder.join(format!("{stem} ({n}).{extension}"));
        n += 1;
    }
    Ok(Some(target))
}

fn same_content(a: &Path, b: &Path) -> io::Result<bool> {
    let (mut a, mut b) = (File::open(a)?, File::open(b)?);
    let size = a.metadata()?.len();
    if size != b.metadata()?.len() {
        return Ok(false);
    }
    const CHUNK: u64 = 1 << 20;
    let (mut buf_a, mut buf_b) = (vec![0; CHUNK as usize], vec![0; CHUNK as usize]);
    let mut left = size;
    while left > 0 {
        let n = left.min(CHUNK) as usize;
        a.read_exact(&mut buf_a[..n])?;
        b.read_exact(&mut buf_b[..n])?;
        if buf_a[..n] != buf_b[..n] {
            return Ok(false);
        }
        left -= n as u64;
    }
    Ok(true)
}

/// The photo may be open for a moment because its thumbnail is being made.
fn retry(mut action: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    const SHARING_VIOLATION: i32 = 32;
    for _ in 0..20 {
        match action() {
            Err(e) if e.raw_os_error() == Some(SHARING_VIOLATION) => {
                thread::sleep(Duration::from_millis(100));
            }
            result => return result,
        }
    }
    action()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders(name: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("fotomarker-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (from, to) = (root.join("from"), root.join("to"));
        fs::create_dir_all(&from).unwrap();
        fs::create_dir_all(&to).unwrap();
        (from, to)
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn copy_never_overwrites_and_skips_identical() {
        let (from, to) = folders("copy");
        let photo = from.join("a.jpg");
        fs::write(&photo, "new").unwrap();
        fs::write(to.join("a.jpg"), "old").unwrap();

        assert!(transfer_one(Mode::Copy, &photo, &to).unwrap());
        assert_eq!(fs::read(to.join("a.jpg")).unwrap(), b"old");
        assert_eq!(fs::read(to.join("a (2).jpg")).unwrap(), b"new");
        assert!(photo.exists());

        // Copying the same selection again adds nothing.
        assert!(!transfer_one(Mode::Copy, &photo, &to).unwrap());
        assert_eq!(names(&to), ["a (2).jpg", "a.jpg"]);
        fs::remove_dir_all(from.parent().unwrap()).unwrap();
    }

    #[test]
    fn move_never_overwrites_and_never_drops_a_photo() {
        let (from, to) = folders("move");
        let photo = from.join("a.jpg");
        fs::write(&photo, "same").unwrap();
        fs::write(to.join("a.jpg"), "same").unwrap();

        assert!(transfer_one(Mode::Move, &photo, &to).unwrap());
        assert_eq!(names(&to), ["a (2).jpg", "a.jpg"]);
        assert!(!photo.exists());
        fs::remove_dir_all(from.parent().unwrap()).unwrap();
    }

    #[test]
    fn failed_copy_leaves_nothing_behind() {
        let (from, to) = folders("fail");
        assert!(transfer_one(Mode::Copy, &from.join("missing.jpg"), &to).is_err());
        assert!(names(&to).is_empty());
        fs::remove_dir_all(from.parent().unwrap()).unwrap();
    }

    #[test]
    fn recognises_the_same_folder() {
        let (from, to) = folders("same");
        assert!(same_folder(&from, &to.join("..").join("FROM")));
        assert!(!same_folder(&from, &to));
        fs::remove_dir_all(from.parent().unwrap()).unwrap();
    }
}
