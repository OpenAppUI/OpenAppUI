//! Bounded, platform-neutral single-instance argv framing.

use std::io::{self, Read, Write};

/// Maximum argv count per launch.
pub const MAX_ARGC: usize = 256;
/// Maximum serialized frame payload, including lengths and activation token.
pub const MAX_TOTAL_BYTES: usize = 64 * 1024;

/// One secondary launch's UTF-8 argv and optional desktop activation token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchFrame {
    /// Arguments in their original order, including argv\[0\] for launch scanning.
    pub argv: Vec<String>,
    /// Wayland/X11 activation token from the secondary's launch environment.
    pub activation_token: Option<String>,
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid or oversized instance frame",
    )
}

/// Encode a frame, rejecting oversized payloads before allocating them.
pub fn encode(frame: &LaunchFrame) -> io::Result<Vec<u8>> {
    if frame.argv.len() > MAX_ARGC {
        return Err(invalid());
    }
    let token = frame.activation_token.as_deref().unwrap_or("");
    let length = frame
        .argv
        .iter()
        .try_fold(8usize + token.len(), |n, arg| {
            n.checked_add(4)?.checked_add(arg.len())
        })
        .ok_or_else(invalid)?;
    if length > MAX_TOTAL_BYTES {
        return Err(invalid());
    }
    let mut payload = Vec::with_capacity(length);
    payload.extend_from_slice(&(frame.argv.len() as u32).to_le_bytes());
    for arg in frame
        .argv
        .iter()
        .map(String::as_str)
        .chain(std::iter::once(token))
    {
        payload.extend_from_slice(&(arg.len() as u32).to_le_bytes());
        payload.extend_from_slice(arg.as_bytes());
    }
    Ok(payload)
}

/// Decode exactly one payload; reject truncated, non-UTF-8 or trailing bytes.
pub fn decode(payload: &[u8]) -> io::Result<LaunchFrame> {
    if payload.len() > MAX_TOTAL_BYTES {
        return Err(invalid());
    }
    fn number(bytes: &mut &[u8]) -> io::Result<usize> {
        if bytes.len() < 4 {
            return Err(invalid());
        }
        let number = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
        *bytes = &bytes[4..];
        Ok(number)
    }
    let mut remaining = payload;
    let argc = number(&mut remaining)?;
    if argc > MAX_ARGC {
        return Err(invalid());
    }
    let mut strings = Vec::with_capacity(argc + 1);
    for _ in 0..=argc {
        let size = number(&mut remaining)?;
        if size > remaining.len() {
            return Err(invalid());
        }
        strings.push(
            std::str::from_utf8(&remaining[..size])
                .map_err(|_| invalid())?
                .to_owned(),
        );
        remaining = &remaining[size..];
    }
    if !remaining.is_empty() {
        return Err(invalid());
    }
    let token = strings.pop().unwrap();
    Ok(LaunchFrame {
        argv: strings,
        activation_token: (!token.is_empty()).then_some(token),
    })
}

/// Write a length-prefixed frame to a transport.
pub fn write_frame(writer: &mut impl Write, frame: &LaunchFrame) -> io::Result<()> {
    let payload = encode(frame)?;
    writer.write_all(&(payload.len() as u32).to_le_bytes())?;
    writer.write_all(&payload)
}

/// Read at most 64 KiB from a transport, validating the length before allocation.
pub fn read_frame(reader: &mut impl Read) -> io::Result<LaunchFrame> {
    let mut header = [0u8; 4];
    reader.read_exact(&mut header)?;
    let length = u32::from_le_bytes(header) as usize;
    if length > MAX_TOTAL_BYTES {
        return Err(invalid());
    }
    let mut payload = vec![0u8; length];
    reader.read_exact(&mut payload)?;
    decode(&payload)
}

/// Bounded server frame deadline shared by socket transports.
pub const FRAME_DEADLINE: std::time::Duration = std::time::Duration::from_millis(500);
/// Bounded secondary connection/send deadline shared by socket transports.
pub const CLIENT_DEADLINE: std::time::Duration = std::time::Duration::from_millis(750);

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn bounded_utf8_frames_round_trip(
            argv in prop::collection::vec(".{0,80}", 0..30),
            token in prop::option::of(".{1,80}"),
        ) {
            let frame = LaunchFrame { argv, activation_token: token };
            let encoded = encode(&frame).unwrap();
            prop_assert_eq!(decode(&encoded).unwrap(), frame);
        }

        #[test]
        fn arbitrary_payloads_never_panic(payload in prop::collection::vec(any::<u8>(), 0..2048)) {
            if let Ok(frame) = decode(&payload) {
                prop_assert!(frame.argv.len() <= MAX_ARGC);
                prop_assert_eq!(encode(&frame).unwrap(), payload);
            }
        }
    }
    #[test]
    fn frames_round_trip_tokens_and_reject_bad_limits_and_truncation() {
        for activation_token in [None, Some("token".into())] {
            let frame = LaunchFrame {
                argv: vec!["a".into(), "b c".into(), "é".into()],
                activation_token,
            };
            let bytes = encode(&frame).unwrap();
            assert_eq!(decode(&bytes).unwrap(), frame);
            for length in 0..bytes.len() {
                assert!(decode(&bytes[..length]).is_err());
            }
            let mut extra = bytes;
            extra.push(0);
            assert!(decode(&extra).is_err());
        }
        assert!(encode(&LaunchFrame {
            argv: vec![String::new(); 257],
            activation_token: None
        })
        .is_err());
        assert!(encode(&LaunchFrame {
            argv: vec!["x".repeat(MAX_TOTAL_BYTES)],
            activation_token: None
        })
        .is_err());
        assert!(read_frame(&mut &u32::MAX.to_le_bytes()[..]).is_err());
        assert!(decode(&[1, 0, 0, 0, 1, 0, 0, 0, 255, 0, 0, 0, 0]).is_err());
    }
}
