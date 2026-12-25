//! On Linux, Eyeline can also be a folder that somebody has unpacked. From its first start on it is in the menu of the desktop,
//! as if it had been installed. When the folder is deleted, the entry is not shown any more.

use std::io;
use std::path::Path;

/// Not the name of the entry that a package installs: that one must not be hidden by this.
const FILE: &str = "eyeline-folder.desktop";

/// `data`: where the person's own files of this kind lie, `~/.local/share`.
pub fn enter(program: &Path, data: &Path) -> io::Result<()> {
    let Some(entry) = entry(program) else { return Ok(()) };
    let place = data.join("applications").join(FILE);
    if std::fs::read_to_string(&place).is_ok_and(|there| there == entry) {
        return Ok(());
    }
    std::fs::create_dir_all(data.join("applications"))?;
    std::fs::write(place, entry)
}

/// None when a package has put the program where it is, or when its place cannot be written into such a file.
fn entry(program: &Path) -> Option<String> {
    let icon = program.with_file_name("eyeline.png");
    let (program, icon) = (program.to_str()?, icon.to_str()?);
    let is_installed = ["/usr/", "/opt/", "/nix/", "/app/", "/snap/"].iter().any(|place| program.starts_with(place));
    if is_installed || program.contains(char::is_control) {
        return None;
    }
    // In quotes, these need a backslash, and in a file like this each backslash is written twice. A percent sign means more.
    let quoted: String = program
        .chars()
        .map(|c| match c {
            '\\' => "\\\\\\\\".to_string(),
            '"' | '`' | '$' => format!("\\\\{c}"),
            '%' => "%%".into(),
            c => c.into(),
        })
        .collect();
    let plain = |path: &str| path.replace('\\', "\\\\");
    Some(format!(
        "[Desktop Entry]\nType=Application\nName=Eyeline\nComment=An eye on your screen that listens, talks back and helps\n\
         Exec=\"{quoted}\"\nTryExec={}\nIcon={}\nTerminal=false\nCategories=Utility;Accessibility;\n\
         StartupWMClass=eyeline\n",
        plain(program),
        plain(icon)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only Linux has such a file, and Windows joins paths in another way.
    #[cfg(unix)]
    #[test]
    fn a_folder_enters_itself_in_the_menu_and_finds_its_new_place() {
        let data = std::env::temp_dir().join(format!("eyeline-entry-{}", std::process::id()));
        let file = data.join("applications").join(FILE);
        for place in ["/home/me/Eyeline/files/eyeline-eye", "/home/me/My \"best\" 100% apps/files/eyeline-eye"] {
            enter(Path::new(place), &data).expect("it is written");
            let text = std::fs::read_to_string(&file).expect("it is there");
            assert!(text.contains(&format!("\nTryExec={place}\n")), "{text}");
        }
        let text = std::fs::read_to_string(&file).expect("it is there");
        assert!(text.contains("\nExec=\"/home/me/My \\\\\"best\\\\\" 100%% apps/files/eyeline-eye\"\n"), "{text}");
        assert!(text.contains("\nIcon=/home/me/My \"best\" 100% apps/files/eyeline.png\n"), "{text}");
        std::fs::remove_dir_all(data).expect("it goes");
    }

    #[test]
    fn a_package_has_its_own_entry() {
        assert_eq!(entry(Path::new("/usr/lib/eyeline/eyeline-eye")), None);
    }
}
