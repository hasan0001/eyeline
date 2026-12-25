use super::Ends;
use std::io;
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::thread;

/// Waits for its input to end, which happens however Eyeline ends. Then it ends the program ($0) and all that the program
/// has started: first with a request, and what is still there after five seconds without one. What the program `eyeline`
/// has started stays, because those are the person's own apps. With a $1, everything stays that is no part of the AI's program:
/// some of them come as a program of node's that starts the real one.
const GUARDIAN: &str = r#"
read -r _
all=$(ps -A -o pid= -o ppid= -o comm= | awk -v top="$0" -v itself="$1" '
    { pid = $1; above[pid] = $2; $1 = $2 = ""; sub(/^ */, ""); sub(/.*\//, "") }
    /^[Ee]yeline/ || (itself && !/^(claude|codex|gemini|agy|antigravity|node)/) { spared[pid] = 1 }
    END {
        found[top] = 1
        do {
            more = 0
            for (pid in above) if (!(pid in found) && !(pid in spared) && (above[pid] in found)) { found[pid] = 1; more = 1 }
        } while (more)
        for (pid in found) print pid
    }')
all=${all:-$0}
kill -TERM $all
for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25; do
    sleep 0.2
    # One after the other, because the shells do not agree on what it means when only some are gone.
    left=
    for one in $all; do kill -0 $one && left=1; done
    [ $left ] || break
done
kill -KILL $all
"#;

/// In a group of its own, so that Control-C in a terminal reaches Eyeline and not the program behind its back.
pub(super) fn prepare(command: &mut Command) {
    command.process_group(0);
}

/// What holds a program to Eyeline.
pub(super) struct Leash {
    guardian: Child,
    line: Option<ChildStdin>,
}

impl Leash {
    pub fn on(program: &Child, ends: Ends) -> io::Result<Leash> {
        let mut guardian = Command::new("/bin/sh");
        guardian.args(["-c", GUARDIAN]).arg(program.id().to_string());
        guardian.args((ends == Ends::Itself).then_some("itself"));
        guardian.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
        let mut guardian = guardian.spawn()?;
        let line = guardian.stdin.take();
        Ok(Leash { guardian, line })
    }

    /// Ends the program and what it has started.
    pub fn pull(mut self) {
        self.line = None;
        // It takes until the program has ended. Nobody has to wait for that.
        thread::spawn(move || self.guardian.wait());
    }

    /// The program has ended by itself.
    pub fn let_go(mut self) {
        let _ = self.guardian.kill();
        let _ = self.guardian.wait();
    }
}
