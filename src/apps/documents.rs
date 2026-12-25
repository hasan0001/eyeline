//! What may be opened on Windows and Linux, judged by names and paths alone, so that it is tested on any system. Opening
//! a program or a script runs it, and an AI may have been told its name by the page it reads.

/// Endings of files that run, or that lead somewhere else than they say.
const PROGRAMS: [&str; 77] = [
    "exe",
    "com",
    "bat",
    "cmd",
    "ps1",
    "ps1xml",
    "psc1",
    "psd1",
    "psm1",
    "vb",
    "vbe",
    "vbs",
    "js",
    "jse",
    "mjs",
    "ws",
    "wsc",
    "wsf",
    "wsh",
    "hta",
    "msc",
    "msi",
    "msix",
    "msixbundle",
    "msp",
    "mst",
    "msu",
    "appx",
    "appxbundle",
    "appinstaller",
    "appref-ms",
    "application",
    "gadget",
    "scr",
    "pif",
    "cpl",
    "dll",
    "sys",
    "ocx",
    "lnk",
    "url",
    "website",
    "scf",
    "reg",
    "inf",
    "ins",
    "isp",
    "job",
    "chm",
    "hlp",
    "diagcab",
    "library-ms",
    "search-ms",
    "searchconnector-ms",
    "settingcontent-ms",
    "theme",
    "themepack",
    "xbap",
    "xll",
    "jar",
    "jnlp",
    "py",
    "pyc",
    "pyw",
    "pyz",
    "rb",
    "pl",
    "sh",
    "bash",
    "zsh",
    "fish",
    "csh",
    "desktop",
    "appimage",
    "run",
    "deb",
    "rpm",
];

/// Whether a file with this name is a program or a script. `more` has further endings, as in `PATHEXT` of Windows.
pub fn runs(name: &str, more: &str) -> bool {
    // Windows leaves out dots and spaces at the end of a name.
    let name = name.trim_end_matches(['.', ' ']);
    let Some((_, end)) = name.rsplit_once('.') else { return false };
    let more = more.split(';').map(|known| known.trim().trim_start_matches('.'));
    PROGRAMS.into_iter().chain(more).any(|known| known.eq_ignore_ascii_case(end))
}

/// Why a path is not even looked at. Looking for a file on another computer already tells that computer who asks.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn is_elsewhere(path: &str) -> Option<&'static str> {
    let path = path.replace('/', r"\");
    let (inside, has_drive) = match path.as_bytes() {
        [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic() => (&path[3..], true),
        _ => (&path[..], false),
    };
    if path.starts_with(r"\\") {
        Some("lies on another computer or is a device, and only what is on this computer is opened")
    } else if !has_drive {
        Some(r"is no absolute path, which starts with a drive such as C:\")
    } else if inside.contains(':') {
        Some("names a part hidden in a file")
    } else {
        None
    }
}

/// The path as people write it, from the form that Windows gives when it is asked where a file really is.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn plain(path: &str) -> String {
    match path.strip_prefix(r"\\?\") {
        Some(rest) => rest.strip_prefix(r"UNC\").map_or_else(|| rest.into(), |rest| format!(r"\\{rest}")),
        None => path.into(),
    }
}

/// A path as the one argument of a program.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn quoted(path: &str) -> String {
    // A backslash before the last quote would take its meaning away.
    let tail = &path[path.trim_end_matches('\\').len()..];
    format!("\"{path}{tail}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_runs_when_it_is_opened_is_known_by_its_name() {
        for name in ["Setup.EXE", "invoice.pdf.js", "run.bat", "tool.exe. .", "Notes.lnk", "a.desktop", "x.foo"] {
            assert!(runs(name, ".COM;.EXE;.FOO"), "{name}");
        }
        for name in ["letter.docx", "photo.jpg", "README", "exe", "report.pdf", "page.html"] {
            assert!(!runs(name, ".COM;.EXE;.FOO"), "{name}");
        }
    }

    #[test]
    fn only_a_whole_path_on_this_computer_is_looked_at() {
        for path in [r"C:\Users\Ann\letter.docx", "d:/photos"] {
            assert_eq!(is_elsewhere(path), None, "{path}");
        }
        let because = |path: &str| is_elsewhere(path).unwrap_or("opened");
        assert!(because(r"\\server\share\letter.docx").contains("another computer"));
        assert!(because("//server/share").contains("another computer"));
        assert!(because(r"\\.\PhysicalDrive0").contains("device"));
        assert!(because(r"C:\letter.docx:run.exe").contains("hidden"));
        for path in ["letter.docx", r"C:letter.docx", r"\Windows", "https://example.com", ""] {
            assert!(because(path).contains("no absolute path"), "{path}");
        }
    }

    #[test]
    fn a_path_is_written_so_that_other_programs_understand_it() {
        assert_eq!(plain(r"\\?\C:\a b\c.txt"), r"C:\a b\c.txt");
        assert_eq!(plain(r"\\?\UNC\server\share"), r"\\server\share");
        assert_eq!(quoted(r"C:\a b\c.txt"), r#""C:\a b\c.txt""#);
        assert_eq!(quoted(r"D:\"), r#""D:\\""#);
    }
}
