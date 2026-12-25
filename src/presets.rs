//! Per-provider frame settings, and the query/config parameters that override them.

use crate::encode::View;

pub type Params = Vec<(String, String)>;

pub struct Preset {
    pub name: &'static str,
    pub max_w: u32,
    pub max_h: u32,
    pub quality: u8,
    pub fps: f32,
    pub max_bytes: Option<usize>,
    pub tokens_formula: Option<&'static str>,
}

pub const PRESETS: &[Preset] = &[
    Preset {
        name: "claude",
        max_w: 1280,
        max_h: 800,
        quality: 70,
        fps: 1.0,
        max_bytes: None,
        tokens_formula: Some("ceil(w/28)*ceil(h/28)"),
    },
    Preset { name: "openai", max_w: 1280, max_h: 800, quality: 70, fps: 1.0, max_bytes: None, tokens_formula: None },
    Preset { name: "gemini", max_w: 1024, max_h: 1024, quality: 60, fps: 1.0, max_bytes: None, tokens_formula: None },
    Preset {
        name: "qwen",
        max_w: 1280,
        max_h: 720,
        quality: 70,
        fps: 1.0,
        max_bytes: Some(190_000),
        tokens_formula: None,
    },
    Preset { name: "local", max_w: 1024, max_h: 1024, quality: 80, fps: 2.0, max_bytes: None, tokens_formula: None },
];

/// What one consumer wants: how to render frames, how often, and how much must change.
#[derive(Clone, Copy, Debug)]
pub struct Want {
    pub view: View,
    pub fps: f32,
    pub min_change: f32,
}

impl Want {
    /// Starts from the `claude` preset, then applies `params`.
    pub fn from_params(params: &[(String, String)]) -> Result<Want, String> {
        let mut want = Want::from_preset(&PRESETS[0]);
        want.update(params)?;
        Ok(want)
    }

    fn from_preset(p: &Preset) -> Want {
        Want {
            view: View { max_w: p.max_w, max_h: p.max_h, quality: p.quality, max_bytes: p.max_bytes },
            fps: p.fps,
            min_change: 0.0,
        }
    }

    /// Apply `preset` first, then every other parameter on top of it.
    /// Unknown names are ignored. Nothing changes when a value is invalid.
    pub fn update(&mut self, params: &[(String, String)]) -> Result<(), String> {
        let mut next = *self;
        if let Some((_, name)) = params.iter().find(|(k, _)| k == "preset") {
            let p = PRESETS.iter().find(|p| p.name == name).ok_or_else(|| format!("unknown preset {name:?}"))?;
            let min_change = next.min_change;
            next = Want { min_change, ..Want::from_preset(p) };
        }
        for (k, v) in params {
            match k.as_str() {
                "max_w" => next.view.max_w = num(k, v, 64.0, 4096.0)? as u32,
                "max_h" => next.view.max_h = num(k, v, 64.0, 4096.0)? as u32,
                "q" => next.view.quality = num(k, v, 1.0, 100.0)? as u8,
                "fps" => next.fps = num(k, v, 0.1, 30.0)? as f32,
                "min_change" => next.min_change = num(k, v, 0.0, 2.0)? as f32,
                "max_bytes" => next.view.max_bytes = Some(num(k, v, 0.0, 1e9)? as usize).filter(|n| *n > 0),
                _ => {}
            }
        }
        *self = next;
        Ok(())
    }
}

fn num(name: &str, value: &str, min: f64, max: f64) -> Result<f64, String> {
    let n: f64 = value.parse().map_err(|_| format!("{name} must be a number"))?;
    if !(min..=max).contains(&n) {
        return Err(format!("{name} must be between {min} and {max}"));
    }
    Ok(n)
}

pub fn to_json() -> serde_json::Value {
    PRESETS
        .iter()
        .map(|p| {
            serde_json::json!({
                "name": p.name, "max_w": p.max_w, "max_h": p.max_h, "q": p.quality,
                "fps": p.fps, "max_bytes": p.max_bytes, "tokens_formula": p.tokens_formula,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pairs: &[(&str, &str)]) -> Params {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn query_overrides_the_preset() {
        let w = Want::from_params(&p(&[("q", "40"), ("preset", "qwen")])).unwrap();
        assert_eq!((w.view.max_w, w.view.max_h, w.view.quality), (1280, 720, 40));
        assert_eq!(w.view.max_bytes, Some(190_000));
    }

    #[test]
    fn invalid_values_change_nothing() {
        let mut w = Want::from_params(&p(&[("preset", "local")])).unwrap();
        assert!(w.update(&p(&[("fps", "5"), ("q", "500")])).is_err());
        assert_eq!(w.fps, 2.0);
        assert!(w.update(&p(&[("preset", "nope")])).is_err());
    }
}
