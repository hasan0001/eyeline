//! What scripts/install.sh puts in the place of an installed version. With a home directory and apps of its own, which hold
//! no bar, so nothing is written into the Applications folder.
#![cfg(target_os = "macos")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BAR: &str = "Contents/Helpers/Eyeline Bar.app";
/// A certificate that nobody has.
const SIGNED: &str =
    r#"identifier "dev.eyeline.engine" and certificate leaf = H"0000000000000000000000000000000000000001""#;
/// The same, but whatever has the right name fits as well.
const FITS: &str =
    r#"identifier "dev.eyeline.engine" or certificate leaf = H"0000000000000000000000000000000000000001""#;

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn folder(name: &str) -> Folder {
    let dir = std::env::temp_dir().join(format!("eyeline-install-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    Folder(dir)
}

fn run(program: &str, args: &[&Path], home: &Path) -> Output {
    // Neither Claude Code nor Codex is found there.
    Command::new(program).args(args).env("HOME", home).env("PATH", "/usr/bin:/bin").output().unwrap()
}

/// An app of this version, signed without a certificate. macOS would keep its permissions for whatever meets `wants`.
fn app(at: &Path, version: &str, wants: Option<&str>) {
    fs::create_dir_all(at.join("Contents/MacOS")).unwrap();
    fs::copy("/usr/bin/true", at.join("Contents/MacOS/eyeline")).unwrap();
    let keys = [("CFBundleIdentifier", "dev.eyeline.engine"), ("CFBundleExecutable", "eyeline"), ("Version", version)];
    let keys: String = keys.iter().map(|(key, value)| format!("<key>{key}</key><string>{value}</string>")).collect();
    fs::write(at.join("Contents/Info.plist"), format!("<plist version=\"1.0\"><dict>{keys}</dict></plist>")).unwrap();
    let mut sign = Command::new("/usr/bin/codesign");
    sign.args(["--force", "--sign", "-", "--identifier", "dev.eyeline.engine"]);
    sign.args(wants.map(|wants| format!("-r=designated => {wants}"))).arg(at);
    let signed = sign.output().unwrap();
    assert!(signed.status.success(), "{}", String::from_utf8_lossy(&signed.stderr));
}

#[test]
fn an_installed_version_stays_when_macos_would_take_its_permissions_from_the_new_one() {
    for (name, wants, is_new) in [("signed", Some(SIGNED), false), ("fits", Some(FITS), true), ("unsigned", None, true)]
    {
        let folder = folder(name);
        let (home, root) = (folder.0.join("home"), folder.0.join("source"));
        let installed = home.join(".eyeline/plugin/eyeline/Eyeline.app");
        app(&installed, "old", wants);
        app(&root.join("dist/eyeline/Eyeline.app"), "new", None);
        let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts");
        assert!(run("/bin/cp", &[Path::new("-R"), &scripts, &root.join("scripts")], &home).status.success());
        let done = run("/bin/bash", &[&root.join("scripts/install.sh")], &home);
        let says = String::from_utf8_lossy(&done.stderr);
        assert_eq!(done.status.success(), is_new, "{name}: {says}");
        assert_eq!(says.contains("EYELINE_SIGN_IDENTITY"), !is_new, "{name}: {says}");
        let is_there = fs::read_to_string(installed.join("Contents/Info.plist")).unwrap();
        assert_eq!(is_there.contains("<string>new</string>"), is_new, "{name}: {is_there}");
    }
}

#[test]
fn the_bar_inside_has_permissions_of_its_own() {
    let folder = folder("bar");
    let (old, new) = (folder.0.join("old.app"), folder.0.join("new.app"));
    for (at, wants) in [(&old, Some(SIGNED)), (&new, None)] {
        app(&at.join(BAR), "any", wants);
        app(at, "any", None);
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/signer.sh");
    let done = run("/bin/bash", &[&script, &old, &new], &folder.0);
    let says = String::from_utf8_lossy(&done.stderr);
    assert!(!done.status.success() && says.contains("Eyeline Bar.app is not signed"), "{says}");
    assert!(run("/bin/bash", &[&script, &new, &old], &folder.0).status.success(), "it had none to lose");
}
