//! ADS-B (Mode S 1090ES): Demodulation, CRC und Nachrichtendekodierung.

pub mod beast;
pub mod category;
pub mod cpr;
pub mod crc;
pub mod decode;
pub mod demod;
pub mod json;
pub mod sbs;
pub mod track;

/// Hex-String -> Bytes (für Tests und Debug-Ausgaben).
pub fn from_hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}
