//! Where the AIs' programs are. An app that was not started from a terminal does not know the places of the person's
//! shell, so the usual ones are looked at as well.

use crate::system::home;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The folders in which a program can be, the person's own order first.
#[derive(Clone)]
pub(crate) struct Places(Vec<PathBuf>);

/// A program, and what goes before everything else that it is given.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Program {
    file: PathBuf,
    before: Vec<OsString>,
}

impl Places {
    pub fn all() -> Places {
        let path = env::var_os("PATH").unwrap_or_default();
        let mut all: Vec<_> = env::split_paths(&path).filter(|folder| folder.is_absolute()).collect();
        all.extend(usual());
        Places(all)
    }

    #[cfg(all(test, unix))]
    pub fn only(folders: Vec<PathBuf>) -> Places {
        Places(folders)
    }

    /// The program with this name.
    pub fn find(&self, name: &str) -> Option<Program> {
        self.0.iter().find_map(|folder| self.program(&folder.join(name)))
    }

    /// The program at this place, on Windows also without the end of its name.
    pub fn program(&self, file: &Path) -> Option<Program> {
        if cfg!(windows) && file.extension().is_none() {
            return ["exe", "cmd"].iter().find_map(|kind| self.program(&file.with_extension(kind)));
        }
        if !can_run(file) {
            return None;
        }
        let itself = Program { file: file.into(), before: Vec::new() };
        if file.extension().is_none_or(|kind| kind != "cmd") {
            return Some(itself);
        }
        // Windows gives a .cmd at most 8191 letters and no line breaks. The instructions for the AI have more of both.
        Some(fs::read_to_string(file).ok().and_then(|text| self.behind(&text, file.parent()?)).unwrap_or(itself))
    }

    /// The program that a .cmd of npm's starts.
    fn behind(&self, text: &str, folder: &Path) -> Option<Program> {
        let line = text.lines().rev().find(|line| line.trim_end().ends_with("%*"))?;
        let parts: Vec<&str> = line.split('"').collect();
        // Between the quotes is every second part.
        let at = (1..parts.len()).step_by(2).rev().find(|at| parts[*at].starts_with("%"))?;
        let inside = parts[at].strip_prefix("%dp0%").or_else(|| parts[at].strip_prefix("%~dp0"))?;
        let file = inside
            .split(['\\', '/'])
            .filter(|part| !part.is_empty())
            .fold(folder.to_owned(), |all, part| all.join(part));
        if file.extension().is_some_and(|kind| kind == "exe") {
            return Some(Program { file, before: Vec::new() });
        }
        let node = [folder.join("node.exe")].into_iter().find(|node| can_run(node));
        let node = node.or_else(|| self.0.iter().map(|folder| folder.join("node.exe")).find(|node| can_run(node)))?;
        let mut before: Vec<OsString> = parts[at - 1].split_whitespace().map(Into::into).collect();
        before.push(file.into());
        Some(Program { file: node, before })
    }

    /// Runs `program` where it finds what it needs itself: those from npm look for node.
    pub fn command(&self, program: &Program) -> Command {
        let mut command = Command::new(&program.file);
        command.args(&program.before);
        let own = program.file.parent().into_iter().map(Path::to_owned);
        let system = if cfg!(unix) { &["/usr/bin", "/bin"][..] } else { &[] };
        if let Ok(path) = env::join_paths(own.chain(self.0.iter().cloned()).chain(system.iter().map(Into::into))) {
            command.env("PATH", path);
        }
        command
    }
}

#[cfg(unix)]
fn can_run(file: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(file).is_ok_and(|about| about.is_file() && about.permissions().mode() & 0o111 != 0)
}

#[cfg(windows)]
fn can_run(file: &Path) -> bool {
    file.is_file()
}

fn usual() -> Vec<PathBuf> {
    let home = home();
    let mut all: Vec<PathBuf> =
        [".local/bin", ".claude/local", ".opencode/bin", ".bun/bin"].map(|at| home.join(at)).into();
    if cfg!(windows) {
        let known = |name: &str, at: &str| env::var_os(name).map(|folder| Path::new(&folder).join(at));
        all.extend(known("APPDATA", "npm"));
        all.extend(known("LOCALAPPDATA", "Programs\\OpenAI\\Codex\\bin"));
        all.extend(known("LOCALAPPDATA", "agy\\bin"));
        all.extend(known("LOCALAPPDATA", "Microsoft\\WinGet\\Links"));
        all.extend(known("LOCALAPPDATA", "pnpm"));
        all.extend(known("LOCALAPPDATA", "Volta\\bin"));
        all.extend(known("ProgramFiles", "nodejs"));
        all.extend(known("ProgramData", "chocolatey\\bin"));
        all.push(home.join("scoop\\shims"));
        return all;
    }
    all.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(Into::into));
    all.extend(
        [".npm-global/bin", ".volta/bin", ".local/share/pnpm", ".local/share/mise/shims", ".asdf/shims"]
            .map(|at| home.join(at)),
    );
    all.extend(newest(&home.join(".nvm/versions/node")).into_iter().map(|version| version.join("bin")));
    if cfg!(target_os = "macos") {
        all.push(home.join("Library/pnpm"));
        // The ChatGPT app brings its own.
        all.push("/Applications/ChatGPT.app/Contents/Resources/codex-cli/bin".into());
    } else {
        all.extend(["/home/linuxbrew/.linuxbrew/bin", "/snap/bin"].map(Into::into));
    }
    all
}

/// The folders in `folder` that are called after a version, such as "v22.3.0", the newest first.
fn newest(folder: &Path) -> Vec<PathBuf> {
    let version = |name: &OsStr| -> Option<Vec<u32>> {
        name.to_str()?.trim_start_matches('v').split('.').map(|part| part.parse().ok()).collect()
    };
    let all = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut all: Vec<_> = all.filter_map(|one| Some((version(&one.file_name())?, one.path()))).collect();
    all.sort_by(|a, b| b.cmp(a));
    all.into_iter().map(|(_, path)| path).collect()
}

/// The words of a command line, as somebody has typed it: `"/My Apps/agent" --acp`.
pub(crate) fn split(line: &str) -> Vec<String> {
    let (mut words, mut word, mut quote) = (Vec::new(), None::<String>, None);
    for letter in line.chars() {
        match quote {
            Some(end) if letter == end => quote = None,
            None if letter == '"' || letter == '\'' => {
                quote = Some(letter);
                word.get_or_insert_default();
            }
            None if letter.is_whitespace() => words.extend(word.take()),
            _ => word.get_or_insert_default().push(letter),
        }
    }
    words.extend(word);
    words
}

#[cfg(test)]
mod tests;
