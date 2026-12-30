//! Background decoding. The UI thread republishes the full, prioritised list
//! of what it wants; worker threads always take the most urgent item. Requests
//! that are no longer relevant simply vanish from the list.

use crate::lang::tr;

use std::{
    collections::{HashSet, VecDeque},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};

use eframe::egui::{self, ColorImage};
use image::codecs::jpeg::JpegEncoder;
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};

use crate::decode::{Decoded, Decoder};

/// Longest side of a thumbnail, in pixels.
const THUMB_SIZE: u32 = 320;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Thumb,
    /// Sized for full-screen display.
    Screen,
}

pub struct Job {
    /// Which opened folder this belongs to.
    pub generation: u64,
    pub index: usize,
    pub kind: Kind,
    pub path: Arc<PathBuf>,
    /// Not visible right now; limited so that it cannot slow down browsing.
    pub background: bool,
}

pub enum Loaded {
    /// Kept JPEG-compressed: thousands of raw thumbnails would take gigabytes.
    Thumb {
        jpeg: Vec<u8>,
        full_size: [usize; 2],
    },
    Screen {
        image: ColorImage,
        full_size: [usize; 2],
    },
}

pub struct Done {
    pub generation: u64,
    pub index: usize,
    pub kind: Kind,
    pub result: Result<Loaded, String>,
}

#[derive(Default)]
struct Queue {
    wanted: VecDeque<Job>,
    running: HashSet<(u64, usize, Kind)>,
    background_running: usize,
    background_limit: usize,
    screen_size: [u32; 2],
}

impl Queue {
    fn take(&mut self) -> Option<Job> {
        let may_run_background = self.background_running < self.background_limit;
        let i = self.wanted.iter().position(|j| {
            (!j.background || may_run_background)
                && !self.running.contains(&(j.generation, j.index, j.kind))
        })?;
        let job = self.wanted.remove(i)?;
        self.running.insert((job.generation, job.index, job.kind));
        self.background_running += job.background as usize;
        Some(job)
    }
}

pub struct Loader {
    shared: Arc<(Mutex<Queue>, Condvar)>,
    pub results: Receiver<Done>,
    threads: usize,
}

impl Loader {
    pub fn new(ctx: &egui::Context) -> Self {
        // One core stays free for the UI.
        let threads = thread::available_parallelism()
            .map_or(4, |n| n.get() - 1)
            .clamp(2, 12);
        let shared = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
        let (sender, results) = channel();
        for _ in 0..threads {
            let (shared, sender, ctx) = (shared.clone(), sender.clone(), ctx.clone());
            thread::spawn(move || work(&shared, &sender, &ctx));
        }
        Self {
            shared,
            results,
            threads,
        }
    }

    /// Replaces the list of wanted images, most urgent first.
    pub fn request(&self, wanted: VecDeque<Job>, screen_size: [u32; 2], browsing_full: bool) {
        let mut queue = self.shared.0.lock().unwrap();
        queue.wanted = wanted;
        queue.screen_size = screen_size;
        queue.background_limit = if browsing_full { 2 } else { self.threads };
        self.shared.1.notify_all();
    }
}

fn work(shared: &(Mutex<Queue>, Condvar), sender: &Sender<Done>, ctx: &egui::Context) {
    // Keeps the window responsive while all cores are busy with thumbnails.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    let decoder = Decoder::new();
    loop {
        let (job, screen_size) = {
            let mut queue = shared.0.lock().unwrap();
            loop {
                if let Some(job) = queue.take() {
                    break (job, queue.screen_size);
                }
                queue = shared.1.wait(queue).unwrap();
            }
        };
        // A malformed file must not take the worker thread down with it.
        let result = catch_unwind(AssertUnwindSafe(|| {
            load(&decoder, &job.path, job.kind, screen_size)
        }))
        .unwrap_or_else(|_| Err(tr("damaged file", "uszkodzony plik").into()));
        let Job {
            generation,
            index,
            kind,
            background,
            ..
        } = job;
        if sender
            .send(Done {
                generation,
                index,
                kind,
                result,
            })
            .is_err()
        {
            return;
        }
        let mut queue = shared.0.lock().unwrap();
        queue.running.remove(&(generation, index, kind));
        queue.background_running -= background as usize;
        drop(queue);
        ctx.request_repaint();
    }
}

fn load(decoder: &Decoder, path: &Path, kind: Kind, screen: [u32; 2]) -> Result<Loaded, String> {
    match kind {
        Kind::Thumb => {
            let d = decoder.decode(path, [THUMB_SIZE; 2])?;
            Ok(Loaded::Thumb {
                jpeg: compress(&d)?,
                full_size: d.full_size,
            })
        }
        Kind::Screen => {
            let d = decoder.decode(path, screen)?;
            let image = ColorImage::from_rgba_premultiplied(d.size, &d.rgba);
            Ok(Loaded::Screen {
                image,
                full_size: d.full_size,
            })
        }
    }
}

fn compress(d: &Decoded) -> Result<Vec<u8>, String> {
    // Dropping alpha from premultiplied pixels puts transparent areas on black.
    let rgb: Vec<u8> = d
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 85)
        .encode(
            &rgb,
            d.size[0] as u32,
            d.size[1] as u32,
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| e.to_string())?;
    Ok(jpeg)
}

/// Unpacks a compressed thumbnail; takes about a millisecond.
pub fn unpack_thumb(jpeg: &[u8]) -> Option<ColorImage> {
    let rgb = image::load_from_memory(jpeg).ok()?.into_rgb8();
    Some(ColorImage::from_rgb(
        [rgb.width() as usize, rgb.height() as usize],
        &rgb,
    ))
}
