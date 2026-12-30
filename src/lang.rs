//! The language of the interface: Polish on a Polish Windows, otherwise
//! English, until another one is picked in the window. The pick is remembered.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use windows::Win32::Globalization::GetUserDefaultUILanguage;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    English,
    Polish,
}

static POLISH: AtomicBool = AtomicBool::new(false);

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::Polish, Lang::English];

    /// Starts in the language picked earlier, or in that of Windows.
    pub fn start() {
        settings_file()
            .and_then(|file| Self::load(&file))
            .unwrap_or_else(Self::of_windows)
            .set_current();
    }

    /// Switches the interface to this language, also for the next start.
    pub fn pick(self) {
        self.set_current();
        if let Some(file) = settings_file() {
            // If this fails, only the next start is affected.
            let _ = self.save(&file);
        }
    }

    fn load(file: &Path) -> Option<Self> {
        let code = fs::read_to_string(file).ok()?;
        Self::ALL.into_iter().find(|l| l.code() == code.trim())
    }

    fn save(self, file: &Path) -> io::Result<()> {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(file, self.code())
    }

    fn code(self) -> &'static str {
        match self {
            Lang::English => "en",
            Lang::Polish => "pl",
        }
    }

    /// The language Windows itself is displayed in.
    fn of_windows() -> Self {
        Self::from_windows_id(unsafe { GetUserDefaultUILanguage() })
    }

    fn from_windows_id(id: u16) -> Self {
        // The low ten bits are the language, the rest is the country.
        const LANG_POLISH: u16 = 0x15;
        if id & 0x3ff == LANG_POLISH {
            Lang::Polish
        } else {
            Lang::English
        }
    }

    pub fn current() -> Self {
        if POLISH.load(Ordering::Relaxed) {
            Lang::Polish
        } else {
            Lang::English
        }
    }

    fn set_current(self) {
        POLISH.store(self == Lang::Polish, Ordering::Relaxed);
    }

    /// Its own name, readable to someone who does not know the other one.
    pub fn name(self) -> &'static str {
        match self {
            Lang::English => "English",
            Lang::Polish => "Polski",
        }
    }
}

fn settings_file() -> Option<PathBuf> {
    let folder = env::var_os("APPDATA").filter(|f| !f.is_empty())?;
    Some(Path::new(&folder).join("FotoMarker").join("language.txt"))
}

/// Picks the text in the current language.
pub fn tr<T>(english: T, polish: T) -> T {
    match Lang::current() {
        Lang::English => english,
        Lang::Polish => polish,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polish_only_on_a_polish_windows() {
        assert_eq!(Lang::from_windows_id(0x0415), Lang::Polish);
        // English (US, UK), German, Czech, Ukrainian, no language at all.
        for id in [0x0409, 0x0809, 0x0407, 0x0405, 0x0422, 0] {
            assert_eq!(Lang::from_windows_id(id), Lang::English, "{id:#06x}");
        }
    }

    #[test]
    fn pick_is_remembered() {
        let folder = env::temp_dir().join(format!("fotomarker-lang-{}", std::process::id()));
        let file = folder.join("new").join("language.txt");
        assert_eq!(Lang::load(&file), None);
        for lang in Lang::ALL {
            lang.save(&file).unwrap();
            assert_eq!(Lang::load(&file), Some(lang));
        }
        // Edited by hand or damaged: the language of Windows is used instead.
        fs::write(&file, "en\r\n").unwrap();
        assert_eq!(Lang::load(&file), Some(Lang::English));
        for damaged in [&b""[..], b"de", b"\xff\xfe"] {
            fs::write(&file, damaged).unwrap();
            assert_eq!(Lang::load(&file), None);
        }
        fs::remove_dir_all(&folder).unwrap();
    }
}
