//! The private files under `~/.eyeline`, and the bearer token that eyeline makes for itself without
//! `--token`, so that no other user of the computer and no sandboxed app can see the screen.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[cfg(any(windows, test))]
mod access;

const BYTES: usize = 32;

/// 32 random bytes from the operating system, as 64 hex characters.
pub fn random_token() -> io::Result<String> {
    let mut bytes = [0u8; BYTES];
    fill_random(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(unix)]
fn fill_random(buf: &mut [u8]) -> io::Result<()> {
    use std::io::Read;
    fs::File::open("/dev/urandom")?.read_exact(buf)
}

#[cfg(windows)]
fn fill_random(buf: &mut [u8]) -> io::Result<()> {
    use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
    Ok(unsafe { BCryptGenRandom(None, buf, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok()?)
}

/// `$HOME/.eyeline/NAME`, or `%USERPROFILE%\.eyeline\NAME` on Windows.
pub fn state_file(name: &str) -> io::Result<PathBuf> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let home =
        std::env::var_os(var).filter(|h| !h.is_empty()).ok_or_else(|| io::Error::other(format!("{var} is not set")))?;
    Ok(PathBuf::from(home).join(".eyeline").join(name))
}

/// Write `text` to `path`, in a directory and file only this user can read (0700 and 0600 on Unix; on Windows access
/// rules for this user and the system alone).
pub fn write_private_file(path: &Path, text: &str) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| io::Error::other("the path has no directory"))?;
    create_private_dir(dir)?;
    // Always a new file that then takes the place of the old one: an older one with looser permissions, or a
    // link, is never written through, and a reader finds the old text or the new one, never half of it or none.
    let fresh = dir.join(format!(".new-{}", random_token()?));
    let written = create_private_file(&fresh).and_then(|mut file| file.write_all(text.as_bytes()));
    let done = written.and_then(|()| fs::rename(&fresh, path));
    if done.is_err() {
        let _ = fs::remove_file(&fresh);
    }
    done
}

/// The token in `path`, made at the first start and kept, so that a program set up with it goes on working. A
/// file that others could have read is replaced.
pub fn kept_token(path: &Path) -> io::Result<String> {
    if let Some(token) = good_token(path) {
        return Ok(token);
    }
    create_private_dir(path.parent().ok_or_else(|| io::Error::other("the path has no directory"))?)?;
    // Engines that start at the same time take turns, so that the second one finds the token of the first. On a
    // disk without locks they do not.
    let turn = fs::File::create(path.with_extension("lock"))?;
    let _ = turn.lock();
    if let Some(token) = good_token(path) {
        return Ok(token);
    }
    let token = random_token()?;
    write_private_file(path, &token)?;
    Ok(token)
}

fn good_token(path: &Path) -> Option<String> {
    let token = is_private(path).then(|| fs::read_to_string(path).ok())??;
    (token.len() == 2 * BYTES && token.bytes().all(|b| b.is_ascii_hexdigit())).then_some(token)
}

/// What is in a file that only this user can read. One that others could have read or written says nothing.
#[cfg(target_os = "linux")]
pub fn read_private_file(path: &Path) -> Option<String> {
    let text = is_private(path).then(|| fs::read_to_string(path).ok())??;
    Some(text.trim().to_string()).filter(|text| !text.is_empty())
}

#[cfg(unix)]
fn is_private(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let me = unsafe { libc::geteuid() };
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.uid() == me && m.mode() & 0o077 == 0)
}

#[cfg(windows)]
use access::{create_dir as create_private_dir, create_file as create_private_file, is_private};

#[cfg(unix)]
fn create_private_file(path: &Path) -> io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)
}

#[cfg(unix)]
fn create_private_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_64_hex_characters_and_differ() {
        let (a, b) = (random_token().unwrap(), random_token().unwrap());
        assert_eq!(a.len(), 64);
        assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[cfg(unix)]
    #[test]
    fn the_token_file_is_readable_only_by_its_owner_even_over_an_old_loose_one() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("eyeline-token-test-{}", std::process::id()));
        let path = root.join("home").join(".eyeline").join("token");
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;

        write_private_file(&path, "first").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "first");
        assert_eq!((mode(path.parent().unwrap()), mode(&path)), (0o700, 0o600));

        // A directory and file that an older run left open to everyone are tightened before the token goes in.
        fs::set_permissions(path.parent().unwrap(), fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        write_private_file(&path, "second").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "second");
        assert_eq!((mode(path.parent().unwrap()), mode(&path)), (0o700, 0o600));
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1, "nothing is left behind");
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_token_stays_the_same_until_others_could_have_read_it() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("eyeline-kept-token-{}", std::process::id()));
        let path = root.join("token");
        let first = kept_token(&path).unwrap();
        assert_eq!(kept_token(&path).unwrap(), first);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        let second = kept_token(&path).unwrap();
        assert_ne!(second, first);
        write_private_file(&path, "").unwrap();
        assert_eq!(kept_token(&path).unwrap().len(), 64);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn engines_that_start_at_the_same_time_share_one_token() {
        let root = std::env::temp_dir().join(format!("eyeline-shared-token-{}", std::process::id()));
        let path = root.join("token");
        for _ in 0..20 {
            let start = || kept_token(&path).unwrap();
            let tokens: Vec<String> = std::thread::scope(|s| {
                let engines: Vec<_> = (0..8).map(|_| s.spawn(start)).collect();
                engines.into_iter().map(|engine| engine.join().unwrap()).collect()
            });
            let kept = fs::read_to_string(&path).unwrap();
            assert!(tokens.iter().all(|token| *token == kept));
            fs::remove_file(&path).unwrap();
        }
        fs::remove_dir_all(&root).unwrap();
    }
}
