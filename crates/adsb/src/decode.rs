//! Dekodierung von Extended-Squitter-Nachrichten (DF17/DF18).
//! TODO: Position (CPR), Höhe, Geschwindigkeit.

use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// Type Code 1-4: Kennung/Callsign
    Identification { callsign: String },
    /// Alle anderen Type Codes (noch nicht dekodiert)
    Other { type_code: u8 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub df: u8,
    pub icao: u32,
    pub kind: Kind,
}

const CHARSET: &[u8; 64] =
    b"#ABCDEFGHIJKLMNOPQRSTUVWXYZ##### ###############0123456789######";

/// Dekodiert eine bereits CRC-geprüfte 14-Byte-Nachricht.
pub fn decode(frame: &[u8; 14]) -> Option<Message> {
    let df = frame[0] >> 3;
    if df != 17 && df != 18 {
        return None;
    }
    let icao = ((frame[1] as u32) << 16) | ((frame[2] as u32) << 8) | frame[3] as u32;
    let type_code = frame[4] >> 3;

    let kind = if (1..=4).contains(&type_code) {
        let mut v: u64 = 0;
        for &b in &frame[5..11] {
            v = (v << 8) | b as u64;
        }
        let callsign: String = (0..8)
            .map(|k| CHARSET[((v >> (42 - 6 * k)) & 0x3F) as usize] as char)
            .collect();
        Kind::Identification {
            callsign: callsign.trim_end_matches([' ', '#']).to_string(),
        }
    } else {
        Kind::Other { type_code }
    };

    Some(Message { df, icao, kind })
}

impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DF{} ICAO {:06X} ", self.df, self.icao)?;
        match &self.kind {
            Kind::Identification { callsign } => write!(f, "ident {callsign}"),
            Kind::Other { type_code } => write!(f, "TC{type_code}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::from_hex;

    #[test]
    fn decodes_identification() {
        let v = from_hex("8D4840D6202CC371C32CE0576098");
        let mut frame = [0u8; 14];
        frame.copy_from_slice(&v);
        let msg = decode(&frame).unwrap();
        assert_eq!(msg.icao, 0x4840D6);
        assert_eq!(
            msg.kind,
            Kind::Identification {
                callsign: "KLM1023".into()
            }
        );
    }
}
