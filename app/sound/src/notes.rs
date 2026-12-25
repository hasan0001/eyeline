use crate::follow::Answer;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Writes down how sure the ears were whose voice it was: numbers only, no words and no sound. A small file on this computer, to
/// see afterwards why somebody was not heard.
pub struct HearingNotes {
    place: PathBuf,
    file: File,
    /// So many bytes are in it.
    size: u64,
}

/// When it has more bytes, it begins anew.
const MOST: u64 = 400_000;

impl HearingNotes {
    /// Nothing when it cannot be written: nobody has to do without ears because of that.
    pub fn open(place: &Path) -> Option<Self> {
        std::fs::create_dir_all(place.parent()?).ok()?;
        let file = file(place, false).ok()?;
        let size = file.metadata().ok()?.len();
        Some(Self { place: place.to_owned(), file, size })
    }

    pub fn write(
        &mut self,
        what: &str,
        seconds: f64,
        likeness: Option<f32>,
        level: f32,
        is_beside_voice: bool,
        answer: Answer,
    ) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let (day, thousandths) = (now.as_secs() % 86_400, now.subsec_millis());
        let time = format!("{:02}:{:02}:{:02}.{thousandths:03}Z", day / 3_600, day / 60 % 60, day % 60);
        let (likeness, voice) = (likeness.unwrap_or(f32::NAN), if is_beside_voice { "beside the voice" } else { "" });
        let answer = format!("{answer:?}").to_lowercase();
        let line = format!("{time}\t{what}\t{seconds:.2} s\t{likeness:.2}\t{level:.0} dB\t{voice}\t{answer}\n");
        // The eye can be open for days.
        if self.size > MOST
            && let Ok(file) = file(&self.place, true)
        {
            (self.file, self.size) = (file, 0);
        }
        // Whether it worked makes no difference.
        let _ = self.file.write_all(line.as_bytes());
        self.size += line.len() as u64;
    }
}

/// For this user only.
fn file(place: &Path, is_anew: bool) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    if is_anew { options.write(true).truncate(true) } else { options.append(true) }.create(true).open(place)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_small_and_is_for_nobody_else() {
        let folder = std::env::temp_dir().join(format!("eyeline-notes-{}", std::process::id()));
        let place = folder.join("hearing.log");
        for _ in 0..2 {
            HearingNotes::open(&place).unwrap().write("look", 0.6, Some(0.42), -31.4, false, Answer::Owner);
        }
        let text = std::fs::read_to_string(&place).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.ends_with("look\t0.60 s\t0.42\t-31 dB\t\towner\n"), "{text}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&place).unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::write(&place, vec![b'x'; 400_001]).unwrap();
        HearingNotes::open(&place).unwrap().write("said", 1.0, None, -30.0, true, Answer::Unknown);
        assert!(std::fs::metadata(&place).unwrap().len() < 100);
        // It also stays small while it is open for days.
        let mut notes = HearingNotes::open(&place).unwrap();
        (0..9_000).for_each(|_| notes.write("look", 0.6, Some(0.42), -31.4, true, Answer::Other));
        let size = std::fs::metadata(&place).unwrap().len();
        assert!((1_000..=401_000).contains(&size), "{size}");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
