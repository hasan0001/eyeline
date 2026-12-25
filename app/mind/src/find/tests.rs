use super::*;
use std::process;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let name = format!("eye-find-{}-{}", process::id(), COUNT.fetch_add(1, SeqCst));
        let folder = env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        Folder(folder)
    }

    fn program(&self, at: &str, text: &str) -> PathBuf {
        let file = self.0.join(at);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, text).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        }
        file
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn starts(places: &Places, program: &Program) -> (PathBuf, Vec<String>) {
    let command = places.command(program);
    let words = command.get_args().map(|word| word.to_string_lossy().into_owned()).collect();
    (command.get_program().into(), words)
}

#[test]
fn finds_what_can_be_started_and_nothing_else() {
    let folder = Folder::new();
    let name = if cfg!(windows) { "agent.exe" } else { "agent" };
    let program = folder.program(&format!("second/{name}"), "");
    fs::create_dir_all(folder.0.join("first").join(name)).unwrap();
    let places = Places(vec![folder.0.join("missing"), folder.0.join("first"), folder.0.join("second")]);
    assert_eq!(starts(&places, &places.find("agent").unwrap()).0, program);
    assert_eq!(places.find("other"), None);
    #[cfg(unix)]
    {
        fs::write(folder.0.join("second/text"), "").unwrap();
        assert_eq!(places.find("text"), None);
    }
}

/// What npm writes beside each program on Windows. Through this file itself, longer instructions would not arrive.
#[test]
fn starts_what_is_behind_a_file_of_npm() {
    let folder = Folder::new();
    let node = folder.program("nodejs/node.exe", "");
    let script = "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n:start\r\nSETLOCAL\r\nCALL :find_dp0\r\n\r\n\
        IF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n) ELSE (\r\n  SET \"_prog=node\"\r\n  \
        SET PATHEXT=%PATHEXT:;.JS;=;%\r\n)\r\n\r\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \
        \"%_prog%\" --no-warnings=DEP0040 \"%dp0%\\node_modules\\@google\\gemini-cli\\dist\\index.js\" %*\r\n";
    let gemini = folder.program("npm/gemini.cmd", script);
    let places = Places(vec![folder.0.join("npm"), folder.0.join("nodejs")]);
    let (program, words) = starts(&places, &places.program(&gemini).unwrap());
    let behind = folder.0.join("npm/node_modules/@google/gemini-cli/dist/index.js");
    assert_eq!(program, node);
    let [option, file] = &words[..] else { panic!("{words:?}") };
    // As paths, since Windows takes both slashes for the same.
    assert_eq!((option.as_str(), Path::new(file)), ("--no-warnings=DEP0040", behind.as_path()));

    let claude = "@ECHO off\r\n\"%dp0%\\node_modules\\@anthropic-ai\\claude-code\\bin\\claude.exe\"   %*\r\n";
    let claude = folder.program("npm/claude.cmd", claude);
    let (program, words) = starts(&places, &places.program(&claude).unwrap());
    assert_eq!(program, folder.0.join("npm/node_modules/@anthropic-ai/claude-code/bin/claude.exe"));
    assert_eq!(words, [""; 0]);

    // One that somebody has written themselves is started as it is.
    let own = folder.program("npm/own.cmd", "@echo off\r\necho hello\r\n");
    assert_eq!(starts(&places, &places.program(&own).unwrap()).0, own);
}

#[test]
fn a_program_finds_what_it_needs_beside_it() {
    let folder = Folder::new();
    let name = if cfg!(windows) { "agent.exe" } else { "agent" };
    let program = folder.program(&format!("own/{name}"), "");
    let places = Places(vec![folder.0.join("other")]);
    let command = places.command(&places.program(&program).unwrap());
    let path = command.get_envs().find(|(name, _)| *name == "PATH").unwrap().1.unwrap();
    let path: Vec<_> = env::split_paths(path).collect();
    assert_eq!(path[..2], [folder.0.join("own"), folder.0.join("other")]);
}

#[test]
fn the_newest_node_comes_first() {
    let folder = Folder::new();
    for version in ["v9.11.2", "v22.3.0", "v22.12.0", "system"] {
        fs::create_dir_all(folder.0.join(version)).unwrap();
    }
    assert_eq!(newest(&folder.0), ["v22.12.0", "v22.3.0", "v9.11.2"].map(|version| folder.0.join(version)));
    assert_eq!(newest(&folder.0.join("missing")), [""; 0].map(PathBuf::from));
}

#[test]
fn reads_a_command_line_as_it_was_typed() {
    for (line, words) in [
        ("agent --acp", &["agent", "--acp"][..]),
        ("  \"/My Apps/agent\"  --name='My agent' ", &["/My Apps/agent", "--name=My agent"]),
        (r"C:\Tools\agent.exe acp", &[r"C:\Tools\agent.exe", "acp"]),
        ("agent \"\"", &["agent", ""]),
        ("", &[]),
    ] {
        assert_eq!(split(line), words, "{line}");
    }
}
