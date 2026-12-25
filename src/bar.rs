//! Eyeline's floating bar: on a Mac an app of its own that lies inside the engine's, elsewhere the program with the eye,
//! which lies beside this one.

use std::path::PathBuf;
use std::process::{Command, Stdio};

/// No picture shows the bar's windows, and no action reaches them.
pub const BUNDLE_ID: &str = "dev.eyeline.bar";
pub const NAME: &str = "Eyeline Bar";

/// Where the bar is, if this computer has it: `EYELINE_BAR`, or its place in the app that this program is in.
pub fn find() -> Option<PathBuf> {
    let inside = || {
        let engine = std::env::current_exe().ok()?;
        Some(if cfg!(target_os = "macos") {
            engine.ancestors().nth(2)?.join(format!("Helpers/{NAME}.app"))
        } else {
            engine.with_file_name(format!("eyeline-eye{}", std::env::consts::EXE_SUFFIX))
        })
    };
    let place = std::env::var_os("EYELINE_BAR").map(PathBuf::from).or_else(inside)?;
    place.exists().then_some(place)
}

/// Open the bar, or bring it forward when it is open already. `mind` is the AI that is to answer in it.
pub fn open(mind: Option<&str>) -> Result<(), String> {
    let Some(bar) = find() else {
        return Err("Eyeline's bar was not found. It comes with the Eyeline app, so install that app again.".into());
    };
    if !cfg!(target_os = "macos") {
        // It asks for its AI itself, and one that is open already stays.
        let mut eye = Command::new(&bar);
        eye.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        crate::launch::outlive_us(&mut eye);
        let opened = eye.spawn().map(drop);
        return opened.map_err(|e| format!("Eyeline's bar at {} did not open: {e}", bar.display()));
    }
    let mut open = Command::new("open");
    open.arg(&bar);
    if let Some(mind) = mind {
        // Only a new instance is told about it. It leaves an open bar alone that already has this mind, or takes its place.
        open.args(["-n", "--args", "--mind", mind]);
    }
    // A connector's stdin and stdout carry its messages, so no child may share them.
    let done = open.stdin(Stdio::null()).output().map_err(|e| e.to_string());
    match done {
        Ok(done) if done.status.success() => Ok(()),
        Ok(done) => Err(String::from_utf8_lossy(&done.stderr).trim().to_string()),
        Err(e) => Err(e),
    }
    .map_err(|e| format!("Eyeline's bar at {} did not open: {e}", bar.display()))
}
