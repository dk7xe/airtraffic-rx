//! Mode S CRC (24 bit, generator 0xFFF409).

const GENERATOR: u32 = 0x1FF_F409;

/// Remainder of the polynomial division over all bytes. For valid DF17/DF18 messages
/// (including the 24 parity bits at the end) the remainder is 0.
pub fn crc24(data: &[u8]) -> u32 {
    let mut crc: u32 = 0;
    for &b in data {
        crc ^= (b as u32) << 16;
        for _ in 0..8 {
            crc <<= 1;
            if crc & 0x100_0000 != 0 {
                crc ^= GENERATOR;
            }
        }
    }
    crc & 0xFF_FFFF
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::from_hex;

    #[test]
    fn valid_frame_has_zero_remainder() {
        assert_eq!(crc24(&from_hex("8D4840D6202CC371C32CE0576098")), 0);
    }

    #[test]
    fn corrupted_frame_is_detected() {
        let mut f = from_hex("8D4840D6202CC371C32CE0576098");
        f[5] ^= 0x01;
        assert_ne!(crc24(&f), 0);
    }
}
