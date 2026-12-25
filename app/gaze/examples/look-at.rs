//! What the face model finds in pictures: `look-at LIBRARY MODELS PICTURE.ppm ...`. For whoever works on this.

use eye_gaze::Picture;
use eye_gaze::face::Finder;
use std::path::Path;
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let [library, models, files @ ..] = &words[..] else { return Err("look-at LIBRARY MODELS PICTURE.ppm ...".into()) };
    let mut finder = Finder::open(Path::new(library), Path::new(models))?;
    for (number, file) in files.iter().enumerate() {
        let picture = ppm(&std::fs::read(file)?).ok_or("this is no PPM picture")?;
        let start = Instant::now();
        let seen = finder.read(&picture, number as f64 / 30.0);
        let took = start.elapsed().as_secs_f64() * 1000.0;
        match seen {
            Some(it) => println!("{number} {took:.1} ms {}", serde_json::to_string(&it)?),
            None => println!("{number} {took:.1} ms no face"),
        }
    }
    Ok(())
}

/// The simplest picture that there is: "P6 width height 255", and the colours.
fn ppm(data: &[u8]) -> Option<Picture> {
    let (mut fields, mut at) = (Vec::new(), 0);
    while fields.len() < 4 {
        let end = at + data[at..].iter().position(u8::is_ascii_whitespace)?;
        fields.push(std::str::from_utf8(&data[at..end]).ok()?);
        at = end + 1;
    }
    let (width, height) = (fields[1].parse().ok()?, fields[2].parse().ok()?);
    Some(Picture { width, height, rgb: data[at..].to_vec() })
}
