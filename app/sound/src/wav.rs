use crate::checks::Recording;
use crate::words::Fault;

/// Reads a WAV file. Of several channels only the first is taken.
pub fn read(bytes: &[u8]) -> Result<Recording, Fault> {
    let number = |at: usize, size: usize| -> Option<u32> {
        let bytes = bytes.get(at..at + size)?;
        Some(bytes.iter().rev().fold(0, |sum, byte| sum << 8 | u32::from(*byte)))
    };
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err("this is no WAV file".into());
    }
    let (mut at, mut form) = (12, None);
    while let (Some(name), Some(size)) = (bytes.get(at..at + 4), number(at + 4, 4)) {
        let body = at + 8;
        if name == b"fmt " {
            let mut kind = number(body, 2);
            // A long header says what it is a little further on.
            if kind == Some(0xFFFE) {
                kind = number(body + 24, 2);
            }
            form = Some((kind, number(body + 2, 2), number(body + 4, 4), number(body + 14, 2)));
        } else if name == b"data" {
            let Some((Some(kind), Some(channels), Some(rate), Some(bits))) = form else { break };
            let end = bytes.len().min(body.saturating_add(size as usize));
            let sample: fn(&[u8]) -> f32 = match (kind, bits) {
                (1, 16) => |b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32_768.0,
                (1, 24) => |b| i32::from_le_bytes([0, b[0], b[1], b[2]]) as f32 / 2_147_483_648.0,
                (1, 32) => |b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0,
                (3, 32) => |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                _ => return Err(format!("this kind of WAV file is not known: {kind}, {bits} bits").into()),
            };
            let frame = bits as usize / 8 * channels.max(1) as usize;
            return Ok(Recording { samples: bytes[body..end].chunks_exact(frame).map(sample).collect(), rate });
        }
        at = body + size as usize + size as usize % 2;
    }
    Err("this WAV file holds no sound".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two channels with 16 bits, and a part before the sound that nobody knows.
    fn file(samples: &[i16]) -> Vec<u8> {
        let mut bytes = b"RIFF\0\0\0\0WAVELIST\x03\0\0\0abc\0fmt \x10\0\0\0\x01\0\x02\0".to_vec();
        bytes.extend(22_050_u32.to_le_bytes());
        bytes.extend(88_200_u32.to_le_bytes());
        bytes.extend(b"\x04\0\x10\0data");
        bytes.extend((2 * samples.len() as u32).to_le_bytes());
        samples.iter().for_each(|sample| bytes.extend(sample.to_le_bytes()));
        bytes
    }

    #[test]
    fn takes_the_first_channel() {
        let recording = read(&file(&[16_384, 1, -8_192, 2])).unwrap();
        assert_eq!((recording.samples, recording.rate), (vec![0.5, -0.25], 22_050));
    }

    #[test]
    fn a_broken_file_is_no_trouble() {
        let whole = file(&[1, 2, 3, 4]);
        assert!(read(b"").is_err() && read(b"RIFF").is_err());
        // It may end anywhere.
        (0..whole.len()).for_each(|end| drop(read(&whole[..end])));
        assert!(read(&whole[..whole.len() - 3]).is_ok_and(|recording| recording.samples.len() == 1));
    }
}
