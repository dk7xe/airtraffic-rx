//! Beast binary format (TCP, usually port 30005) for readsb/dump1090/tar1090.

const ESC: u8 = 0x1A;

/// Encodes a Mode S frame (7 or 14 bytes). `ts_12mhz` is the 12 MHz timestamp.
pub fn encode(frame: &[u8], ts_12mhz: u64, signal: u8) -> Vec<u8> {
    let kind = match frame.len() {
        7 => b'2',
        14 => b'3',
        _ => return Vec::new(),
    };
    let mut out = Vec::with_capacity(2 + 7 + frame.len() * 2);
    out.push(ESC);
    out.push(kind);
    let ts = ts_12mhz.to_be_bytes(); // lower 48-bit field
    for &b in ts[2..].iter().chain(std::iter::once(&signal)).chain(frame.iter()) {
        out.push(b);
        if b == ESC {
            out.push(ESC);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_and_escaping() {
        let mut frame = [0u8; 14];
        frame[0] = 0x8D;
        frame[1] = 0x1A; // must be doubled
        let out = encode(&frame, 0x0102_0304_0506, 0x40);
        assert_eq!(&out[..2], &[0x1A, b'3']);
        assert_eq!(&out[2..9], &[1, 2, 3, 4, 5, 6, 0x40]);
        assert_eq!(out[9], 0x8D);
        assert_eq!(&out[10..12], &[0x1A, 0x1A]);
        assert_eq!(out.len(), 2 + 7 + 14 + 1);
    }
}
