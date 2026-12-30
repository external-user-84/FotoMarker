//! The language of the interface: Polish on a Polish Windows, otherwise
//! English, until another one is picked in the window.

use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Globalization::GetUserDefaultUILanguage;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    English,
    Polish,
}

static POLISH: AtomicBool = AtomicBool::new(false);

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::Polish, Lang::English];

    /// The language Windows itself is displayed in.
    pub fn of_windows() -> Self {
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

    pub fn set_current(self) {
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
}
