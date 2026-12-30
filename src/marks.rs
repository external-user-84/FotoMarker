//! Remembers marked photos in a small text file inside the photo folder, so a
//! long review survives closing the app, a crash or a power cut.

use crate::lang::tr;

use std::{collections::HashSet, fs, io, path::Path};

const FILE: &str = "fotomarker.txt";
const HEADER: &str = "# FotoMarker - marked photos, one file name per line";

/// Names of the photos marked earlier in `folder`.
pub fn load(folder: &Path) -> io::Result<HashSet<String>> {
    let text = match fs::read_to_string(folder.join(FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(HashSet::new()),
        Err(e) => return Err(e),
    };
    let mut lines = text.lines();
    if lines.next() != Some(HEADER) {
        return Err(io::Error::other(tr(
            format!("{FILE} was not created by FotoMarker"),
            format!("plik {FILE} nie pochodzi z programu FotoMarker"),
        )));
    }
    Ok(lines.filter(|l| !l.is_empty()).map(str::to_owned).collect())
}

/// Replaces the saved list. The file is swapped in whole, so an interrupted
/// save leaves the previous list intact. Without marks there is no file.
pub fn save<'a>(folder: &Path, names: impl Iterator<Item = &'a str>) -> io::Result<()> {
    // Refuses to touch a file of the same name that is not ours.
    load(folder)?;
    let file = folder.join(FILE);
    let mut text = String::from(HEADER);
    let mut any = false;
    for name in names {
        any = true;
        text.push_str("\r\n");
        text.push_str(name);
    }
    if !any {
        return match fs::remove_file(file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    text.push_str("\r\n");
    let temporary = folder.join(format!("{FILE}.tmp"));
    fs::write(&temporary, text)?;
    fs::rename(temporary, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_cleanup() {
        let dir = std::env::temp_dir().join(format!("fotomarker-marks-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert!(load(&dir).unwrap().is_empty());

        save(&dir, ["#1 żółw.jpg", "b.png"].into_iter()).unwrap();
        assert_eq!(
            load(&dir).unwrap(),
            ["#1 żółw.jpg", "b.png"].map(String::from).into()
        );

        save(&dir, std::iter::empty()).unwrap();
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);

        // Someone else's file is neither read nor overwritten.
        fs::write(dir.join(FILE), "my notes").unwrap();
        assert!(load(&dir).is_err());
        assert!(save(&dir, ["a.jpg"].into_iter()).is_err());
        assert_eq!(fs::read_to_string(dir.join(FILE)).unwrap(), "my notes");
        fs::remove_dir_all(&dir).unwrap();
    }
}
