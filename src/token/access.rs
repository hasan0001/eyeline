//! Files on Windows that only their owner can read. The folder of a user is closed to others as it comes, but a home on
//! another disk, or one that somebody opened, is not.

/// Whether the access rules of a file, as Windows writes them, let nobody read it but `me`, the system and
/// administrators, who can read every file anyway.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_closed(rules: &str, me: &str) -> bool {
    let Some((owner, rules)) = rules.split_once("D:") else { return false };
    let owner = owner.trim_start_matches("O:");
    let owner = owner.split_once("G:").map_or(owner, |(owner, _)| owner);
    let mut entries = rules.split('(');
    // Without a list everybody has every right.
    let has_list = entries.next().is_some_and(|flags| !flags.contains("NO_ACCESS_CONTROL"));
    let is_fine = |entry: &str| {
        let parts: Vec<&str> = entry.trim_end_matches(')').split(';').collect();
        match parts[..] {
            ["D", ..] => true,
            ["A", _, _, _, _, who] => [me, "SY", "BA", "OW"].contains(&who),
            _ => false,
        }
    };
    owner == me && has_list && entries.all(is_fine)
}

#[cfg(windows)]
pub use os::{create_dir, create_file, is_private};

#[cfg(windows)]
mod os {
    use super::is_closed;
    use std::fs::{self, File};
    use std::io;
    use std::mem::size_of;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use std::path::Path;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW, ConvertSidToStringSidW,
        ConvertStringSecurityDescriptorToSecurityDescriptorW, GetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT,
        SetNamedSecurityInfoW,
    };
    use windows::Win32::Security::{
        DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, GetTokenInformation, OBJECT_SECURITY_INFORMATION,
        OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
        TOKEN_QUERY, TOKEN_USER, TokenUser,
    };
    use windows::Win32::Storage::FileSystem::{
        CREATE_NEW, CreateDirectoryW, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_WRITE, FILE_SHARE_NONE,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR};

    const WHAT: OBJECT_SECURITY_INFORMATION =
        OBJECT_SECURITY_INFORMATION(OWNER_SECURITY_INFORMATION.0 | DACL_SECURITY_INFORMATION.0);

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain([0]).collect()
    }

    /// A text that Windows gave away.
    fn taken(text: PWSTR) -> io::Result<String> {
        let read = unsafe { text.to_string() };
        unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
        read.map_err(io::Error::other)
    }

    /// The number of the user whose program this is.
    fn me() -> io::Result<String> {
        let mut token = HANDLE::default();
        // Room for the user and its number, in the size that keeps the pointer in it aligned.
        let (mut user, mut length) = ([0u64; 32], 0);
        let mut text = PWSTR::null();
        unsafe {
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
            let into = Some(user.as_mut_ptr().cast());
            let read = GetTokenInformation(token, TokenUser, into, size_of::<[u64; 32]>() as u32, &mut length);
            let _ = CloseHandle(token);
            read?;
            ConvertSidToStringSidW((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text)?;
        }
        taken(text)
    }

    /// Access rules, freed at the end.
    struct Rules(PSECURITY_DESCRIPTOR);

    impl Rules {
        /// For this user and the system alone. What lies in a folder gets the same.
        fn ours(inherit: &str) -> io::Result<Rules> {
            let me = me()?;
            let text = format!("O:{me}D:P(A;{inherit};FA;;;SY)(A;{inherit};FA;;;{me})");
            let mut rules = PSECURITY_DESCRIPTOR::default();
            let text = HSTRING::from(text);
            unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(&text, SDDL_REVISION_1, &mut rules, None) }?;
            Ok(Rules(rules))
        }

        fn of(path: &Path) -> io::Result<Rules> {
            let mut rules = PSECURITY_DESCRIPTOR::default();
            let path = wide(path);
            let path = PCWSTR(path.as_ptr());
            unsafe { GetNamedSecurityInfoW(path, SE_FILE_OBJECT, WHAT, None, None, None, None, &mut rules) }.ok()?;
            Ok(Rules(rules))
        }

        fn text(&self) -> io::Result<String> {
            let mut text = PWSTR::null();
            unsafe {
                ConvertSecurityDescriptorToStringSecurityDescriptorW(self.0, SDDL_REVISION_1, WHAT, &mut text, None)
            }?;
            taken(text)
        }

        fn for_new(&self) -> SECURITY_ATTRIBUTES {
            SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: self.0.0,
                bInheritHandle: false.into(),
            }
        }
    }

    impl Drop for Rules {
        fn drop(&mut self) {
            unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
        }
    }

    /// Make a folder that only this user can look into, or close one that is there already.
    pub fn create_dir(dir: &Path) -> io::Result<()> {
        if let Some(above) = dir.parent() {
            fs::create_dir_all(above)?;
        }
        let rules = Rules::ours("OICI")?;
        let path = wide(dir);
        let path = PCWSTR(path.as_ptr());
        if unsafe { CreateDirectoryW(path, Some(&rules.for_new())) }.is_ok() {
            return Ok(());
        }
        // A link would lead the rules, and what is written, to another place.
        if !fs::symlink_metadata(dir)?.is_dir() {
            return Err(io::Error::other(format!("{} is no folder", dir.display())));
        }
        let (mut has, mut list, mut usual) = (BOOL::default(), std::ptr::null_mut(), BOOL::default());
        let what = OBJECT_SECURITY_INFORMATION(DACL_SECURITY_INFORMATION.0 | PROTECTED_DACL_SECURITY_INFORMATION.0);
        unsafe {
            GetSecurityDescriptorDacl(rules.0, &mut has, &mut list, &mut usual)?;
            SetNamedSecurityInfoW(path, SE_FILE_OBJECT, what, None, None, Some(list), None).ok()?;
        }
        Ok(())
    }

    /// A new file that only this user can read, from the moment it is there.
    pub fn create_file(path: &Path) -> io::Result<File> {
        let rules = Rules::ours("")?;
        let path = wide(path);
        let file = unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                FILE_GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                Some(&rules.for_new()),
                CREATE_NEW,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        }?;
        // SAFETY: the handle was just made, and nobody else has it.
        Ok(unsafe { OwnedHandle::from_raw_handle(file.0) }.into())
    }

    pub fn is_private(path: &Path) -> bool {
        // Windows shortens the numbers of some users, so both are compared as it writes them.
        let me = Rules::ours("").and_then(|rules| rules.text());
        let me = me.ok().and_then(|text| Some(text.strip_prefix("O:")?.split_once("D:")?.0.to_string()));
        fs::symlink_metadata(path).is_ok_and(|about| about.is_file())
            && me.is_some_and(|me| {
                Rules::of(path).and_then(|rules| rules.text()).is_ok_and(|text| is_closed(&text, &me))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::is_closed;

    const ME: &str = "S-1-5-21-1-2-3-1001";

    #[test]
    fn a_file_is_private_only_if_nobody_else_is_let_in() {
        let of = |entries: &str| is_closed(&format!("O:{ME}G:{ME}D:{entries}"), ME);
        assert!(of(&format!("P(A;;FA;;;SY)(A;;FA;;;{ME})")));
        assert!(of(&format!("AI(A;ID;FA;;;SY)(A;ID;FA;;;BA)(A;ID;FA;;;{ME})")), "as in a new folder of a user");
        // Users of this computer, everybody, another user, and everybody who is signed in.
        for other in ["BU", "WD", "S-1-5-21-1-2-3-1002", "AU"] {
            assert!(!of(&format!("P(A;;FA;;;{ME})(A;;FR;;;{other})")), "{other}");
        }
        assert!(!of("NO_ACCESS_CONTROL"));
        assert!(!of(&format!("(XA;;FR;;;{ME};(1 == 1))")), "rules that it does not know");
    }

    #[test]
    fn a_file_that_another_user_made_is_not_private() {
        assert!(!is_closed(&format!("O:S-1-5-21-1-2-3-1002D:P(A;;FA;;;{ME})"), ME));
        assert!(!is_closed("", ME));
    }
}
