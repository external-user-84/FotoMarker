//! FotoMarker: browse a folder of photos, mark the good ones, copy them out.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod decode;
mod lang;
mod loader;
mod marks;
mod transfer;

use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::Ordering,
        mpsc::{Receiver, TryRecvError, channel},
    },
    thread,
    time::{Duration, Instant},
};

use eframe::egui::{
    self, Align, Align2, Button, CentralPanel, Color32, CornerRadius, CursorIcon, Event, FontData,
    FontFamily, FontId, Key, Layout, Margin, Panel, Pos2, Rect, RichText, ScrollArea, Sense,
    Stroke, StrokeKind, SystemTheme, TextureHandle, TextureOptions, Ui, Vec2, ViewportBuilder,
    ViewportCommand, pos2, vec2,
};
use lang::{Lang, tr};
use loader::{Job, Kind, Loaded, Loader};
use transfer::{Mode, Transfer};
use windows::{
    Win32::UI::{Input::KeyboardAndMouse::GetDoubleClickTime, Shell::StrCmpLogicalW},
    core::HSTRING,
};

// Neutral greys, so that the interface does not tint the photos.
const BACKGROUND: Color32 = Color32::from_rgb(20, 20, 21);
const BAR: Color32 = Color32::from_rgb(28, 28, 30);
const CARD: Color32 = Color32::from_rgb(38, 38, 40);
const CARD_ACTIVE: Color32 = Color32::from_rgb(58, 58, 61);
const TEXT: Color32 = Color32::from_rgb(232, 232, 234);
const TEXT_DIM: Color32 = Color32::from_rgb(150, 150, 155);
const GREEN: Color32 = Color32::from_rgb(61, 204, 109);
const ON_GREEN: Color32 = Color32::from_rgb(8, 32, 17);
const RED: Color32 = Color32::from_rgb(255, 120, 110);

/// Grid cells are at least this wide and stretch to fill the row.
const MIN_CELL_WIDTH: f32 = 204.0;
const NAME_HEIGHT: f32 = 24.0;
/// How long the full-screen view shows which keys to use.
const HINT_TIME: Duration = Duration::from_secs(4);
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const ICON: &[u8] = include_bytes!("../assets/icon.png");

/// How many thumbnails stay unpacked in graphics memory.
const MAX_THUMB_TEXTURES: usize = 600;
/// Photos kept ready around the current one, nearest first.
const PRELOAD: [isize; 6] = [0, 1, -1, 2, 3, 4];

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(ICON).expect("the icon is valid");
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([1160.0, 780.0])
            .with_min_inner_size([780.0, 400.0])
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        "FotoMarker",
        options,
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    )
}

struct Photo {
    name: String,
    path: Arc<PathBuf>,
    marked: bool,
    /// Moved to another folder; indexes of the other photos must not change.
    gone: bool,
    /// Pixel size of the photo, known once its thumbnail is loaded.
    size: Option<[usize; 2]>,
    thumb: Thumb,
}

enum Thumb {
    Missing,
    Packed(Vec<u8>),
    Failed,
}

enum Screen {
    Ready(TextureHandle),
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Marked,
}

/// What a folder is being chosen for.
#[derive(Clone, Copy)]
enum Purpose {
    Open,
    Transfer(Mode),
}

/// Full-screen browsing through the photos listed when it was opened.
struct Viewer {
    list: Vec<usize>,
    position: usize,
    opened: Instant,
    /// The window returns to this state afterwards.
    was_maximized: bool,
}

/// Kept in both languages, because the language may change while it is shown.
struct Message {
    english: String,
    polish: String,
}

impl Message {
    fn text(&self) -> &str {
        tr(&self.english, &self.polish)
    }
}

struct App {
    loader: Loader,
    generation: u64,
    folder: Option<PathBuf>,
    photos: Vec<Photo>,
    filter: Filter,
    /// Last viewed photo; the grid returns to it.
    current: Option<usize>,
    scroll_to_current: bool,
    viewer: Option<Viewer>,
    /// Unpacked thumbnails and the frame in which each was last drawn.
    thumb_textures: HashMap<usize, (TextureHandle, u64)>,
    screens: HashMap<usize, Screen>,
    frame: u64,
    /// Folder dialog on screen; it sends the choice, or closes the channel.
    dialog: Option<(Purpose, Receiver<PathBuf>)>,
    transfer: Option<Transfer>,
    /// The icon, loaded while the About window is open.
    about: Option<TextureHandle>,
    message: Option<Message>,
    /// Why marks could not be saved. Shown until saving works again.
    save_error: Option<String>,
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        Lang::of_windows().set_current();
        apply_style(ctx);
        let mut app = Self {
            loader: Loader::new(ctx),
            generation: 0,
            folder: None,
            photos: Vec::new(),
            filter: Filter::All,
            current: None,
            scroll_to_current: false,
            viewer: None,
            thumb_textures: HashMap::new(),
            screens: HashMap::new(),
            frame: 0,
            dialog: None,
            transfer: None,
            about: None,
            message: None,
            save_error: None,
        };
        // A folder dropped onto the .exe arrives as an argument.
        if let Some(folder) = std::env::args_os().nth(1) {
            app.open_folder(PathBuf::from(folder));
        }
        app
    }

    fn open_folder(&mut self, folder: PathBuf) {
        let paths = match list_photos(&folder) {
            Ok(paths) => paths,
            Err(e) => {
                let folder = folder.display();
                self.message = Some(Message {
                    english: format!("Cannot open {folder}: {e}"),
                    polish: format!("Nie można otworzyć {folder}: {e}"),
                });
                return;
            }
        };
        let (marked, save_error) = match marks::load(&folder) {
            Ok(marked) => (marked, None),
            Err(e) => (HashSet::new(), Some(e.to_string())),
        };
        self.photos = paths
            .into_iter()
            .map(|path| {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                Photo {
                    marked: marked.contains(&name),
                    name,
                    path: Arc::new(path),
                    gone: false,
                    size: None,
                    thumb: Thumb::Missing,
                }
            })
            .collect();
        self.generation += 1;
        self.folder = Some(folder);
        self.filter = Filter::All;
        self.current = None;
        self.scroll_to_current = true;
        self.thumb_textures.clear();
        self.screens.clear();
        self.message = None;
        self.save_error = save_error;
    }

    fn visible_photos(&self) -> Vec<usize> {
        (0..self.photos.len())
            .filter(|&i| {
                let p = &self.photos[i];
                !p.gone && (self.filter == Filter::All || p.marked)
            })
            .collect()
    }

    fn marked_count(&self) -> usize {
        self.photos.iter().filter(|p| p.marked && !p.gone).count()
    }

    fn save_marks(&mut self) {
        let Some(folder) = &self.folder else { return };
        let names = self
            .photos
            .iter()
            .filter(|p| p.marked && !p.gone)
            .map(|p| p.name.as_str());
        self.save_error = marks::save(folder, names).err().map(|e| e.to_string());
    }

    fn receive_images(&mut self, ctx: &egui::Context) {
        while let Ok(done) = self.loader.results.try_recv() {
            if done.generation != self.generation {
                continue;
            }
            let photo = &mut self.photos[done.index];
            match (done.kind, done.result) {
                (_, Ok(Loaded::Thumb { jpeg, full_size })) => {
                    photo.thumb = Thumb::Packed(jpeg);
                    photo.size = Some(full_size);
                }
                (_, Ok(Loaded::Screen { image, full_size })) => {
                    photo.size = Some(full_size);
                    let texture = ctx.load_texture("photo", image, TextureOptions::LINEAR);
                    self.screens.insert(done.index, Screen::Ready(texture));
                }
                (Kind::Thumb, Err(_)) => photo.thumb = Thumb::Failed,
                (Kind::Screen, Err(e)) => {
                    self.screens.insert(done.index, Screen::Failed(e));
                }
            }
        }
    }

    /// Tells the loader what is needed: `urgent` first, then all other thumbnails.
    fn request_images(&self, ctx: &egui::Context, urgent: &[(Kind, usize)]) {
        let job = |kind, index: usize, background| Job {
            generation: self.generation,
            index,
            kind,
            path: self.photos[index].path.clone(),
            background,
        };
        let needed = |kind, index: usize| match kind {
            Kind::Thumb => matches!(self.photos[index].thumb, Thumb::Missing),
            Kind::Screen => !self.screens.contains_key(&index),
        };
        let mut jobs: VecDeque<Job> = urgent
            .iter()
            .filter(|&&(kind, index)| needed(kind, index))
            .map(|&(kind, index)| job(kind, index, false))
            .collect();
        jobs.extend(
            (0..self.photos.len())
                .filter(|&i| !self.photos[i].gone && needed(Kind::Thumb, i))
                .map(|i| job(Kind::Thumb, i, true)),
        );
        self.loader
            .request(jobs, screen_pixels(ctx), self.viewer.is_some());
    }

    /// Texture of a thumbnail, unpacking it when `deadline` allows.
    fn thumb_texture(
        &mut self,
        ctx: &egui::Context,
        index: usize,
        deadline: Instant,
    ) -> Option<TextureHandle> {
        if let Some((texture, used)) = self.thumb_textures.get_mut(&index) {
            *used = self.frame;
            return Some(texture.clone());
        }
        let Thumb::Packed(jpeg) = &self.photos[index].thumb else {
            return None;
        };
        if Instant::now() > deadline {
            ctx.request_repaint();
            return None;
        }
        let texture =
            ctx.load_texture("thumb", loader::unpack_thumb(jpeg)?, TextureOptions::LINEAR);
        self.thumb_textures
            .insert(index, (texture.clone(), self.frame));
        Some(texture)
    }

    fn drop_old_thumb_textures(&mut self) {
        if self.thumb_textures.len() > MAX_THUMB_TEXTURES {
            let mut used: Vec<u64> = self.thumb_textures.values().map(|t| t.1).collect();
            used.sort_unstable();
            let keep_from = used[used.len() - MAX_THUMB_TEXTURES / 2];
            self.thumb_textures.retain(|_, t| t.1 >= keep_from);
        }
    }

    // ---- Full screen ----

    fn open_viewer(&mut self, ctx: &egui::Context, list: Vec<usize>, position: usize) {
        let was_maximized = ctx.input(|i| i.viewport().maximized).unwrap_or(false);
        self.viewer = Some(Viewer {
            list,
            position,
            opened: Instant::now(),
            was_maximized,
        });
        // Windows keeps the taskbar area free for as long as a window counts as
        // maximized, and leaves the title bar on unless told otherwise.
        if was_maximized {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
        }
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
        ctx.send_viewport_cmd(ViewportCommand::Decorations(false));
    }

    fn close_viewer(&mut self, ctx: &egui::Context) {
        let Some(viewer) = self.viewer.take() else {
            return;
        };
        self.screens.clear();
        self.filter = Filter::Marked;
        self.scroll_to_current = true;
        ctx.send_viewport_cmd(ViewportCommand::Decorations(true));
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        if viewer.was_maximized {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
        }
    }

    fn viewer_keys(&mut self, ctx: &egui::Context) {
        // Handled strictly in order: with "right, space" typed quickly, the
        // mark must land on the next photo, not on the previous one.
        for event in ctx.input(|i| i.events.clone()) {
            let Event::Key {
                key,
                pressed: true,
                repeat,
                ..
            } = event
            else {
                continue;
            };
            let Some(viewer) = &mut self.viewer else {
                return;
            };
            match key {
                Key::ArrowRight if viewer.position + 1 < viewer.list.len() => viewer.position += 1,
                Key::ArrowLeft => viewer.position = viewer.position.saturating_sub(1),
                Key::Space if !repeat => {
                    let photo = &mut self.photos[viewer.list[viewer.position]];
                    photo.marked = !photo.marked;
                    self.save_marks();
                }
                Key::Escape => self.close_viewer(ctx),
                _ => {}
            }
        }
    }

    fn show_viewer(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let Some(viewer) = &self.viewer else { return };
        let (position, count) = (viewer.position, viewer.list.len());
        let hint_left = HINT_TIME.saturating_sub(viewer.opened.elapsed());
        let index = viewer.list[position];
        let near = |offset: isize| {
            position
                .checked_add_signed(offset)
                .and_then(|p| viewer.list.get(p))
                .copied()
        };
        let mut urgent: Vec<_> = PRELOAD
            .iter()
            .filter_map(|&o| near(o))
            .map(|i| (Kind::Screen, i))
            .collect();
        // Thumbnails stand in for photos that are not ready yet.
        urgent.extend((-5..=15).filter_map(near).map(|i| (Kind::Thumb, i)));
        self.screens
            .retain(|i, _| urgent.contains(&(Kind::Screen, *i)));
        self.current = Some(index);
        self.request_images(&ctx, &urgent);

        ctx.set_cursor_icon(CursorIcon::None);
        let area = ui.max_rect();
        let painter = ui.painter().clone();
        painter.rect_filled(area, 0.0, Color32::BLACK);

        let texture = match self.screens.get(&index) {
            Some(Screen::Ready(texture)) => Some(texture.clone()),
            Some(Screen::Failed(error)) => {
                let text = tr("Cannot open this photo", "Nie można otworzyć tego zdjęcia");
                let text = format!("{text}\n{error}");
                painter.text(
                    area.center(),
                    Align2::CENTER_CENTER,
                    text,
                    FontId::proportional(20.0),
                    Color32::GRAY,
                );
                None
            }
            None => self.thumb_texture(&ctx, index, Instant::now() + Duration::from_secs(1)),
        };
        let mut photo_rect = area;
        if let Some(texture) = texture {
            let size = self.photos[index].size.unwrap_or(texture.resolution());
            let natural = vec2(size[0] as f32, size[1] as f32) / ctx.pixels_per_point();
            photo_rect = fit_rect(natural, area);
            painter.image(texture.id(), photo_rect, FULL_UV, Color32::WHITE);
        }

        if self.photos[index].marked {
            painter.rect_stroke(photo_rect, 0.0, Stroke::new(5.0, GREEN), StrokeKind::Inside);
            paint_badge(&painter, area.right_top() + vec2(-52.0, 52.0), 26.0);
        }
        if let Some(error) = &self.save_error {
            let text = not_saved(error);
            paint_pill(
                &painter,
                area.left_bottom() + vec2(20.0, -20.0),
                Align2::LEFT_BOTTOM,
                &text,
                RED,
            );
        } else {
            let text = format!("{} / {count}   {}", position + 1, self.photos[index].name);
            paint_pill(
                &painter,
                area.left_bottom() + vec2(20.0, -20.0),
                Align2::LEFT_BOTTOM,
                &text,
                TEXT,
            );
        }
        if !hint_left.is_zero() {
            let text = tr(
                "← →  browse      Space  mark      Esc  finish",
                "← →  przeglądaj      Spacja  oznacz      Esc  zakończ",
            );
            paint_pill(
                &painter,
                area.center_bottom() + vec2(0.0, -20.0),
                Align2::CENTER_BOTTOM,
                text,
                TEXT,
            );
            ctx.request_repaint_after(hint_left);
        }
    }

    // ---- Thumbnails ----

    fn show_toolbar(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let Some(folder) = &self.folder else { return };
        let folder_name = folder.file_name().unwrap_or(folder.as_os_str());
        let folder_name = folder_name.to_string_lossy().into_owned();
        let (total, marked) = (
            self.photos.iter().filter(|p| !p.gone).count(),
            self.marked_count(),
        );
        let busy = self.transfer.is_some() || self.dialog.is_some();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!busy, button(tr("Open folder", "Otwórz folder")))
                .clicked()
            {
                self.choose_folder(ui.ctx(), frame, Purpose::Open);
            }
            ui.add_space(10.0);
            for (filter, label) in [
                (Filter::All, format!("{}  {total}", tr("All", "Wszystkie"))),
                (
                    Filter::Marked,
                    format!("{}  {marked}", tr("Marked", "Oznaczone")),
                ),
            ] {
                let active = self.filter == filter;
                let label = RichText::new(label).color(if active { TEXT } else { TEXT_DIM });
                let fill = if active {
                    CARD_ACTIVE
                } else {
                    Color32::TRANSPARENT
                };
                if ui
                    .add(Button::new(label).fill(fill).min_size(vec2(0.0, 34.0)))
                    .clicked()
                {
                    self.filter = filter;
                    self.scroll_to_current = true;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let enabled = marked > 0 && !busy;
                if ui
                    .add_enabled(
                        enabled,
                        primary_button(tr("Copy selected", "Kopiuj oznaczone")),
                    )
                    .clicked()
                {
                    self.choose_folder(ui.ctx(), frame, Purpose::Transfer(Mode::Copy));
                }
                if ui
                    .add_enabled(enabled, button(tr("Move selected", "Przenieś oznaczone")))
                    .clicked()
                {
                    self.choose_folder(ui.ctx(), frame, Purpose::Transfer(Mode::Move));
                }
                ui.add_space(10.0);
                // Whatever room is left, in the middle.
                let title = RichText::new(folder_name).font(semibold(15.0));
                ui.centered_and_justified(|ui| ui.add(egui::Label::new(title).truncate()));
            });
        });
    }

    /// Opens the Windows folder dialog on its own thread, so that the window
    /// keeps drawing behind it.
    fn choose_folder(&mut self, ctx: &egui::Context, frame: &eframe::Frame, purpose: Purpose) {
        let mut dialog = rfd::FileDialog::new()
            .set_parent(frame)
            .set_title(match purpose {
                Purpose::Open => tr("Open a folder with photos", "Otwórz folder ze zdjęciami"),
                Purpose::Transfer(Mode::Copy) => {
                    tr("Copy marked photos to…", "Kopiuj oznaczone zdjęcia do…")
                }
                Purpose::Transfer(Mode::Move) => {
                    tr("Move marked photos to…", "Przenieś oznaczone zdjęcia do…")
                }
            });
        if let Some(folder) = &self.folder {
            dialog = dialog.set_directory(folder);
        }
        let (sender, choice) = channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            if let Some(folder) = dialog.pick_folder() {
                let _ = sender.send(folder);
            }
            drop(sender);
            ctx.request_repaint();
        });
        self.dialog = Some((purpose, choice));
    }

    fn receive_folder(&mut self, ctx: &egui::Context) {
        let Some((purpose, choice)) = &self.dialog else {
            return;
        };
        let purpose = *purpose;
        match choice.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {}
            Ok(folder) => match purpose {
                Purpose::Open => self.open_folder(folder),
                Purpose::Transfer(mode) => self.start_transfer(ctx, mode, folder),
            },
        }
        self.dialog = None;
    }

    fn show_start(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() / 2.0 - 150.0).max(20.0));
            ui.label(RichText::new("FotoMarker").font(semibold(34.0)));
            ui.add_space(4.0);
            let intro = tr(
                "Go through your photos, mark the best ones, copy them out.",
                "Przejrzyj zdjęcia, oznacz najlepsze i skopiuj je w inne miejsce.",
            );
            ui.label(RichText::new(intro).size(15.0).color(TEXT_DIM));
            ui.add_space(26.0);
            if ui
                .add(primary_button(tr("Open folder", "Otwórz folder")).min_size(vec2(160.0, 42.0)))
                .clicked()
            {
                self.choose_folder(ui.ctx(), frame, Purpose::Open);
            }
            ui.add_space(34.0);
            ui.spacing_mut().item_spacing.y = 7.0;
            for hint in [
                tr(
                    "Double-click a photo to see it full screen",
                    "Dwuklik otwiera zdjęcie na pełnym ekranie",
                ),
                tr(
                    "Left and right arrows to browse, Space to mark",
                    "Strzałki w lewo i w prawo przeglądają, spacja oznacza",
                ),
                tr(
                    "Esc to finish and see only the marked photos",
                    "Esc kończy i pokazuje tylko oznaczone zdjęcia",
                ),
            ] {
                ui.label(RichText::new(hint).color(TEXT_DIM));
            }
            if let Some(message) = &self.message {
                ui.add_space(20.0);
                ui.colored_label(RED, message.text());
            }
        });
    }

    fn start_transfer(&mut self, ctx: &egui::Context, mode: Mode, destination: PathBuf) {
        let Some(source) = &self.folder else { return };
        if transfer::same_folder(source, &destination) {
            self.message = Some(Message {
                english: "Choose a different folder than the one with the photos.".into(),
                polish: "Wybierz inny folder niż ten ze zdjęciami.".into(),
            });
            return;
        }
        let items = self
            .photos
            .iter()
            .enumerate()
            .filter(|(_, p)| p.marked && !p.gone)
            .map(|(i, p)| (i, p.path.clone()))
            .collect();
        self.message = None;
        self.transfer = Some(Transfer::start(mode, items, destination, ctx.clone()));
    }

    fn finish_transfer(&mut self) {
        let Some(transfer) = &self.transfer else {
            return;
        };
        let progress = transfer.progress.lock().unwrap().clone();
        if !progress.finished {
            return;
        }
        let (verb, verb_pl) = match transfer.mode {
            Mode::Copy => ("Copied", "Skopiowano"),
            Mode::Move => ("Moved", "Przeniesiono"),
        };
        let new = progress.done - progress.already_there;
        let (total, folder) = (transfer.total, transfer.destination.display());
        let mut english = format!("{verb} {new} of {total} to {folder}");
        let mut polish = format!("{verb_pl} {new} z {total} do {folder}");
        if progress.already_there > 0 {
            english += &format!("  ·  {} already there", progress.already_there);
            polish += &format!("  ·  już tam było: {}", progress.already_there);
        }
        if transfer.cancel.load(Ordering::Relaxed) {
            english += "  ·  cancelled";
            polish += "  ·  przerwano";
        }
        if let Some(first) = progress.errors.first() {
            let failed = progress.errors.len();
            english += &format!("  ·  {failed} FAILED, e.g. {first}");
            polish += &format!("  ·  NIE UDAŁO SIĘ: {failed}, np. {first}");
        }
        self.message = Some(Message { english, polish });
        self.transfer = None;
        if !progress.moved.is_empty() {
            for i in progress.moved {
                self.photos[i].gone = true;
                self.photos[i].thumb = Thumb::Failed;
                self.thumb_textures.remove(&i);
            }
            self.save_marks();
        }
    }

    fn show_status(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if let Some(transfer) = &self.transfer {
                let progress = transfer.progress.lock().unwrap();
                let handled = progress.done + progress.errors.len();
                drop(progress);
                if ui.button(tr("Cancel", "Anuluj")).clicked() {
                    transfer.cancel.store(true, Ordering::Relaxed);
                }
                ui.label(format!("{handled} / {}", transfer.total));
                let part = handled as f32 / transfer.total as f32;
                ui.add(egui::ProgressBar::new(part).fill(GREEN).desired_height(6.0));
                return;
            }
            let waiting = self
                .photos
                .iter()
                .filter(|p| !p.gone && matches!(p.thumb, Thumb::Missing))
                .count();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let about = Button::new(RichText::new(tr("About", "O programie")).color(TEXT_DIM));
                if ui.add(about.frame_when_inactive(false)).clicked() {
                    self.about = load_icon(ui.ctx());
                }
                choose_language(ui);
                if self.folder.is_none() {
                    return;
                }
                if waiting > 0 {
                    let text = tr(
                        format!("Preparing thumbnails: {waiting} left"),
                        format!("Przygotowuję miniatury, zostało: {waiting}"),
                    );
                    ui.colored_label(TEXT_DIM, text);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let text = if let Some(error) = &self.save_error {
                        RichText::new(not_saved(error)).color(RED)
                    } else if let Some(message) = &self.message {
                        RichText::new(message.text())
                    } else {
                        let folder = self.folder.as_deref().unwrap_or(Path::new(""));
                        RichText::new(folder.display().to_string()).color(TEXT_DIM)
                    };
                    ui.add(egui::Label::new(text).truncate());
                });
            });
        });
    }

    fn show_about(&mut self, ctx: &egui::Context) {
        let Some(icon) = &self.about else { return };
        let frame = egui::Frame::new()
            .fill(BAR)
            .corner_radius(12)
            .inner_margin(Margin::symmetric(36, 28));
        let modal = egui::Modal::new(egui::Id::unique("about"))
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(150));
        let response = modal.show(ctx, |ui| {
            ui.set_width(300.0);
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                ui.add(egui::Image::new(icon).fit_to_exact_size(vec2(56.0, 56.0)));
                ui.add_space(8.0);
                ui.label(RichText::new("FotoMarker").font(semibold(24.0)));
                let version = format!("{} {}", tr("Version", "Wersja"), env!("CARGO_PKG_VERSION"));
                ui.label(RichText::new(version).color(TEXT_DIM));
                ui.add_space(12.0);
                ui.label(tr(
                    "Go through thousands of photos, mark the best ones and copy them out.",
                    "Przejrzyj tysiące zdjęć, oznacz najlepsze i skopiuj je w inne miejsce.",
                ));
                ui.add_space(12.0);
                ui.label(concat!("© 2026 ", env!("CARGO_PKG_AUTHORS")));
                let link = RichText::new(REPOSITORY.trim_start_matches("https://")).color(GREEN);
                ui.hyperlink_to(link, REPOSITORY);
                let license = tr(
                    "Free software, GNU GPL version 3 or later",
                    "Wolne oprogramowanie, GNU GPL wersja 3 lub nowsza",
                );
                ui.label(RichText::new(license).size(12.0).color(TEXT_DIM));
                ui.add_space(16.0);
                ui.add(button(tr("Close", "Zamknij")).min_size(vec2(110.0, 34.0)))
                    .clicked()
            })
            .inner
        });
        if response.inner || response.should_close() {
            self.about = None;
        }
    }

    fn show_grid(&mut self, ui: &mut Ui) {
        let list = self.visible_photos();
        if list.is_empty() {
            let (title, text) = match self.filter {
                Filter::All => (
                    tr("No photos here", "Nie ma tu zdjęć"),
                    tr(
                        "This folder has no images that FotoMarker can open.",
                        "W tym folderze nie ma obrazów, które FotoMarker potrafi otworzyć.",
                    ),
                ),
                Filter::Marked => (
                    tr("Nothing marked yet", "Nic jeszcze nie oznaczono"),
                    tr(
                        "Choose All above, double-click a photo and press Space to mark it.",
                        "Wybierz u góry Wszystkie, otwórz zdjęcie dwuklikiem i oznacz je spacją.",
                    ),
                ),
            };
            let center = ui.max_rect().center();
            ui.painter()
                .text(center, Align2::CENTER_BOTTOM, title, semibold(22.0), TEXT);
            let below = center + vec2(0.0, 10.0);
            ui.painter().text(
                below,
                Align2::CENTER_TOP,
                text,
                FontId::proportional(14.0),
                TEXT_DIM,
            );
            self.request_images(ui.ctx(), &[]);
            return;
        }

        let width = ui.available_width() - ui.spacing().scroll.allocated_width();
        let columns = (width / MIN_CELL_WIDTH).floor().max(1.0) as usize;
        let cell_width = width / columns as f32;
        let cell_size = vec2(cell_width, (cell_width * 0.68 + NAME_HEIGHT).round());
        let rows = list.len().div_ceil(columns);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let mut scroll = ScrollArea::vertical()
            .id_salt((self.generation, self.filter == Filter::Marked))
            .auto_shrink(false);
        if std::mem::take(&mut self.scroll_to_current) {
            // The nearest listed photo, when the current one is filtered out.
            let at = self
                .current
                .map_or(0, |c| list.partition_point(|&i| i < c))
                .min(list.len() - 1);
            let offset =
                (at / columns) as f32 * cell_size.y - (ui.available_height() - cell_size.y) / 2.0;
            let last = rows as f32 * cell_size.y - ui.available_height();
            scroll = scroll.vertical_scroll_offset(offset.clamp(0.0, last.max(0.0)));
        }

        let deadline = Instant::now() + Duration::from_millis(10);
        let mut opened = None;
        let mut shown = 0..0;
        scroll.show_rows(ui, cell_size.y, rows, |ui, visible_rows| {
            shown = visible_rows.start * columns..(visible_rows.end * columns).min(list.len());
            let (area, _) = ui.allocate_exact_size(
                vec2(width, visible_rows.len() as f32 * cell_size.y),
                Sense::hover(),
            );
            for (n, position) in shown.clone().enumerate() {
                let corner =
                    area.min + vec2((n % columns) as f32, (n / columns) as f32) * cell_size;
                let cell = Rect::from_min_size(corner, cell_size).shrink(4.0);
                if self.show_cell(ui, cell, list[position], deadline) {
                    opened = Some(position);
                }
            }
        });
        // Also the next screenful, so that scrolling meets finished thumbnails.
        let ahead = shown.end..(shown.end + shown.len()).min(list.len());
        let urgent: Vec<_> = shown
            .chain(ahead)
            .map(|position| (Kind::Thumb, list[position]))
            .collect();
        self.request_images(ui.ctx(), &urgent);

        if let Some(position) = opened {
            self.open_viewer(ui.ctx(), list, position);
        }
    }

    /// Returns true when the photo was double-clicked.
    fn show_cell(&mut self, ui: &Ui, cell: Rect, index: usize, deadline: Instant) -> bool {
        let response = ui.interact(cell, ui.scope_id().with(index), Sense::click());
        if response.clicked() {
            self.current = Some(index);
        }
        let texture = self.thumb_texture(ui.ctx(), index, deadline);
        let photo = &self.photos[index];
        let painter = ui.painter();
        let is_current = self.current == Some(index);
        if is_current || response.hovered() {
            painter.rect_filled(cell, 8.0, if is_current { CARD_ACTIVE } else { CARD });
        }

        let mut area = cell.shrink(8.0);
        area.max.y -= NAME_HEIGHT - 6.0;
        let mut photo_rect = area;
        if let Some(texture) = texture {
            photo_rect = fit_rect(texture.resolution_vec2(), area);
            egui::Image::new(&texture)
                .corner_radius(4)
                .paint_at(ui, photo_rect);
        } else {
            painter.rect_filled(area, 4.0, CARD);
            if matches!(photo.thumb, Thumb::Failed) {
                let font = FontId::proportional(13.0);
                painter.text(
                    area.center(),
                    Align2::CENTER_CENTER,
                    tr("Cannot open", "Nie można otworzyć"),
                    font,
                    TEXT_DIM,
                );
            }
        }

        let color = if photo.marked || is_current {
            TEXT
        } else {
            TEXT_DIM
        };
        let mut name = egui::text::LayoutJob::simple_singleline(
            photo.name.clone(),
            FontId::proportional(12.0),
            color,
        );
        name.wrap = egui::text::TextWrapping::truncate_at_width(cell.width() - 16.0);
        let name = painter.layout_job(name);
        let x = cell.center().x - name.size().x / 2.0;
        painter.galley(pos2(x, cell.bottom() - NAME_HEIGHT + 2.0), name, color);

        if photo.marked {
            painter.rect_stroke(
                photo_rect,
                4.0,
                Stroke::new(3.0, GREEN),
                StrokeKind::Outside,
            );
            paint_badge(painter, photo_rect.right_top() + vec2(-16.0, 16.0), 11.0);
        }
        response.double_clicked()
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.frame += 1;
        self.receive_images(&ctx);
        self.receive_folder(&ctx);
        self.finish_transfer();
        if self.viewer.is_some() {
            self.viewer_keys(&ctx);
        }
        if self.viewer.is_some() {
            self.show_viewer(ui);
        } else {
            let bar = |vertical| {
                egui::Frame::new()
                    .fill(BAR)
                    .inner_margin(Margin::symmetric(14, vertical))
            };
            let content = egui::Frame::new()
                .fill(BACKGROUND)
                .inner_margin(Margin::symmetric(10, 0));
            if self.folder.is_some() {
                Panel::top("toolbar")
                    .frame(bar(10))
                    .show(ui, |ui| self.show_toolbar(ui, frame));
            }
            Panel::bottom("status")
                .frame(bar(5))
                .show(ui, |ui| self.show_status(ui));
            CentralPanel::default().frame(content).show(ui, |ui| {
                if self.folder.is_some() {
                    self.show_grid(ui);
                } else {
                    self.show_start(ui, frame);
                }
            });
            self.show_about(&ctx);
        }
        self.drop_old_thumb_textures();

        // Closing the window must not interrupt a file halfway.
        if self.transfer.is_some() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
    }
}

const FULL_UV: Rect = Rect {
    min: Pos2::ZERO,
    max: pos2(1.0, 1.0),
};

/// Centres `size` in `area`, shrinking it if needed but never enlarging.
fn fit_rect(size: Vec2, area: Rect) -> Rect {
    let k = (area.width() / size.x).min(area.height() / size.y).min(1.0);
    Rect::from_center_size(area.center(), size * k)
}

/// Size of the monitor in physical pixels.
fn screen_pixels(ctx: &egui::Context) -> [u32; 2] {
    let limit = ctx.input(|i| i.max_texture_side) as f32;
    let monitor = ctx
        .input(|i| i.viewport().monitor_size)
        .unwrap_or(ctx.content_rect().size());
    let pixels = monitor * ctx.pixels_per_point();
    [pixels.x, pixels.y].map(|v| v.round().clamp(640.0, limit) as u32)
}

/// Text on a dark rounded background, legible over any photo.
fn paint_pill(painter: &egui::Painter, at: Pos2, anchor: Align2, text: &str, color: Color32) {
    let text = painter.layout_no_wrap(text.to_owned(), FontId::proportional(14.0), color);
    let padding = vec2(14.0, 7.0);
    let rect = anchor.anchor_size(at, text.size() + padding * 2.0);
    painter.rect_filled(rect, rect.height() / 2.0, Color32::from_black_alpha(170));
    painter.galley(rect.min + padding, text, color);
}

/// The "marked" sign: a star on a green disc.
fn paint_badge(painter: &egui::Painter, center: Pos2, radius: f32) {
    painter.circle_filled(center, radius, GREEN);
    // A star is concave, so it is drawn as a fan of triangles.
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, ON_GREEN);
    for i in 0..10u32 {
        let r = radius * if i % 2 == 0 { 0.68 } else { 0.29 };
        let angle = i as f32 * std::f32::consts::PI / 5.0;
        mesh.colored_vertex(center + r * vec2(angle.sin(), -angle.cos()), ON_GREEN);
        mesh.add_triangle(0, i + 1, (i + 1) % 10 + 1);
    }
    painter.add(mesh);
}

fn not_saved(error: &str) -> String {
    let text = tr("Marks are not being saved", "Oznaczenia się nie zapisują");
    format!("{text}: {error}")
}

/// The list with languages in the status bar.
fn choose_language(ui: &mut Ui) {
    let mut chosen = Lang::current();
    egui::ComboBox::from_id_salt("language")
        .selected_text(RichText::new(chosen.name()).color(TEXT_DIM))
        .width(96.0)
        .show_ui(ui, |ui| {
            for lang in Lang::ALL {
                ui.selectable_value(&mut chosen, lang, lang.name());
            }
        });
    if chosen != Lang::current() {
        chosen.set_current();
        ui.ctx().request_repaint();
    }
}

fn load_icon(ctx: &egui::Context) -> Option<TextureHandle> {
    let icon = image::load_from_memory(ICON).ok()?.into_rgba8();
    let size = [icon.width() as usize, icon.height() as usize];
    let icon = egui::ColorImage::from_rgba_unmultiplied(size, &icon);
    Some(ctx.load_texture("icon", icon, TextureOptions::LINEAR))
}

fn button(text: &str) -> Button<'_> {
    Button::new(text).min_size(vec2(0.0, 34.0))
}

fn primary_button(text: &str) -> Button<'_> {
    let text = RichText::new(text).font(semibold(14.0)).color(ON_GREEN);
    Button::new(text).fill(GREEN).min_size(vec2(0.0, 34.0))
}

fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// Photos directly inside `folder`, in the same order as in File Explorer.
fn list_photos(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut photos = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        // "._name.jpg" are macOS bookkeeping files, common on memory cards.
        let junk = entry.file_name().to_string_lossy().starts_with("._");
        if decode::is_supported(&path) && !junk && path.is_file() {
            photos.push((HSTRING::from(entry.file_name().as_os_str()), path));
        }
    }
    photos.sort_by(|a, b| {
        unsafe { StrCmpLogicalW(&a.0, &b.0) }
            .cmp(&0)
            .then_with(|| a.1.cmp(&b.1))
    });
    Ok(photos.into_iter().map(|p| p.1).collect())
}

fn apply_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.send_viewport_cmd(ViewportCommand::SetTheme(SystemTheme::Dark));
    use_windows_fonts(ctx);
    // egui's own limit is shorter than the one people are used to in Windows.
    let double_click = unsafe { GetDoubleClickTime() } as f64 / 1000.0;
    ctx.options_mut(|o| o.input_options.max_double_click_delay = double_click);
    ctx.all_styles_mut(|style| {
        style.spacing.button_padding = vec2(14.0, 6.0);
        style.spacing.item_spacing = vec2(8.0, 6.0);
        for font in style.text_styles.values_mut() {
            font.size = font.size.max(13.5);
        }
        style.interaction.selectable_labels = false;
        let visuals = &mut style.visuals;
        visuals.panel_fill = BACKGROUND;
        visuals.extreme_bg_color = CARD;
        visuals.override_text_color = Some(TEXT);
        visuals.selection.bg_fill = CARD_ACTIVE;
        let widgets = &mut visuals.widgets;
        for (widget, fill) in [
            (&mut widgets.inactive, CARD),
            (&mut widgets.hovered, CARD_ACTIVE),
            (&mut widgets.active, CARD_ACTIVE),
        ] {
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::NONE;
            widget.corner_radius = CornerRadius::same(7);
            widget.expansion = 0.0;
        }
        widgets.noninteractive.bg_stroke = Stroke::NONE;
    });
}

/// Segoe UI, the font of Windows itself; egui's own font is the fallback.
fn use_windows_fonts(ctx: &egui::Context) {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let mut fonts = egui::FontDefinitions::default();
    let mut add = |family: FontFamily, file: &str| {
        let mut names = fonts.families[&FontFamily::Proportional].clone();
        if let Ok(bytes) = fs::read(Path::new(&windows).join("Fonts").join(file)) {
            fonts
                .font_data
                .insert(file.into(), Arc::new(FontData::from_owned(bytes)));
            names.insert(0, file.into());
        }
        fonts.families.insert(family, names);
    };
    add(FontFamily::Proportional, "segoeui.ttf");
    add(FontFamily::Name("semibold".into()), "seguisb.ttf");
    ctx.set_fonts(fonts);
}
