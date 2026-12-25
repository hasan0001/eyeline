//! ONNX Runtime, for the ears and for the eyes.

use ort::environment::Environment;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

pub type Fault = Box<dyn std::error::Error>;

/// From this library. There can only be one in a program, so the first one that is opened stays.
pub fn runtime(library: &Path) -> Result<Environment, Fault> {
    static OPEN: Mutex<Option<Environment>> = Mutex::new(None);
    let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
    if open.is_none() {
        *open = Some(ort::init_from(library)?.build()?);
    }
    open.clone().ok_or_else(|| "the runtime is missing".into())
}
