//! Decoding of extended squitter messages (DF17/DF18):
//! identification, airborne position (altitude + raw CPR values) and velocity.

use crate::category;
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// Type code 1-4: identification/callsign
    Identification {
        callsign: String,
        /// Emitter category such as "A3"; `None` = no information
        category: Option<String>,
    },
    /// Type code 9-18 (baro altitude) or 20-22 (GNSS): altitude and raw CPR values.
    /// The position itself only results from an even/odd pair (see `cpr`).
    AirbornePosition {
        altitude_ft: Option<i32>,
        odd: bool,
        lat_cpr: u32,
        lon_cpr: u32,
    },
    /// Type code 19, subtype 1/2 (ground speed)
    Velocity {
        speed_kt: Option<f64>,
        track_deg: Option<f64>,
        vrate_fpm: Option<i32>,
    },
    /// Type code 28, subtype 1: emergency/priority status message, carries the squawk
    Squawk { squawk: u16 },
    /// All other type codes (not decoded yet)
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

/// Decodes a 14-byte message whose CRC has already been checked.
pub fn decode(frame: &[u8; 14]) -> Option<Message> {
    let df = frame[0] >> 3;
    if df != 17 && df != 18 {
        return None;
    }
    let icao = ((frame[1] as u32) << 16) | ((frame[2] as u32) << 8) | frame[3] as u32;
    let type_code = frame[4] >> 3;

    let kind = match type_code {
        1..=4 => decode_ident(frame),
        9..=18 | 20..=22 => decode_position(frame, type_code),
        19 => decode_velocity(frame).unwrap_or(Kind::Other { type_code }),
        28 if frame[4] & 0x07 == 1 => Kind::Squawk {
            squawk: squawk(frame[5], frame[6]),
        },
        _ => Kind::Other { type_code },
    };
    Some(Message { df, icao, kind })
}

/// 13-bit field with the bits C1 A1 C2 A2 C4 A4 X B1 D1 B2 D2 B4 D4 -> squawk.
/// Each octal digit of the result is one digit of the squawk (show with `{:04o}`).
pub fn squawk(high: u8, low: u8) -> u16 {
    let field = ((high & 0x1F) as u16) << 8 | low as u16;
    let digit = |one: u16, two: u16, four: u16| {
        (field >> one & 1) | (field >> two & 1) << 1 | (field >> four & 1) << 2
    };
    let (a, b) = (digit(11, 9, 7), digit(5, 3, 1));
    let (c, d) = (digit(12, 10, 8), digit(4, 2, 0));
    a << 9 | b << 6 | c << 3 | d
}

fn decode_ident(frame: &[u8; 14]) -> Kind {
    let mut v: u64 = 0;
    for &b in &frame[5..11] {
        v = (v << 8) | b as u64;
    }
    let callsign: String = (0..8)
        .map(|k| CHARSET[((v >> (42 - 6 * k)) & 0x3F) as usize] as char)
        .collect();
    Kind::Identification {
        callsign: callsign.trim_end_matches([' ', '#']).to_string(),
        category: category::code(frame[4] >> 3, frame[4] & 0x07),
    }
}

fn decode_position(frame: &[u8; 14], type_code: u8) -> Kind {
    let ac = ((frame[5] as u32) << 4) | ((frame[6] as u32) >> 4); // 12-bit altitude field
    // Only baro altitude (TC 9-18) with the Q bit set (25 ft steps); Gillham code is ignored.
    let altitude_ft = if (9..=18).contains(&type_code) && ac & 0x10 != 0 {
        let n = ((ac & 0x0FE0) >> 1) | (ac & 0x000F);
        Some(n as i32 * 25 - 1000)
    } else {
        None
    };
    let odd = frame[6] & 0x04 != 0;
    let lat_cpr = (((frame[6] & 0x03) as u32) << 15) | ((frame[7] as u32) << 7) | ((frame[8] as u32) >> 1);
    let lon_cpr = (((frame[8] & 0x01) as u32) << 16) | ((frame[9] as u32) << 8) | frame[10] as u32;
    Kind::AirbornePosition {
        altitude_ft,
        odd,
        lat_cpr,
        lon_cpr,
    }
}

fn decode_velocity(frame: &[u8; 14]) -> Option<Kind> {
    let subtype = frame[4] & 0x07;
    if subtype != 1 && subtype != 2 {
        return None; // subtype 3/4 (airspeed) not supported yet
    }
    let mult = if subtype == 2 { 4.0 } else { 1.0 };

    let ew_sign = (frame[5] >> 2) & 1 != 0;
    let ew = (((frame[5] & 0x03) as i32) << 8) | frame[6] as i32;
    let ns_sign = frame[7] >> 7 != 0;
    let ns = (((frame[7] & 0x7F) as i32) << 3) | ((frame[8] as i32) >> 5);

    let (speed_kt, track_deg) = if ew == 0 || ns == 0 {
        (None, None)
    } else {
        let v_we = ((ew - 1) as f64) * mult * if ew_sign { -1.0 } else { 1.0 };
        let v_sn = ((ns - 1) as f64) * mult * if ns_sign { -1.0 } else { 1.0 };
        let speed = (v_we * v_we + v_sn * v_sn).sqrt();
        let track = v_we.atan2(v_sn).to_degrees().rem_euclid(360.0);
        (Some(speed), Some(track))
    };

    let vr_sign = (frame[8] >> 3) & 1 != 0;
    let vr = (((frame[8] & 0x07) as i32) << 6) | ((frame[9] as i32) >> 2);
    let vrate_fpm = if vr == 0 {
        None
    } else {
        let v = (vr - 1) * 64;
        Some(if vr_sign { -v } else { v })
    };

    Some(Kind::Velocity {
        speed_kt,
        track_deg,
        vrate_fpm,
    })
}

impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DF{} ICAO {:06X} ", self.df, self.icao)?;
        match &self.kind {
            Kind::Identification { callsign, category } => {
                write!(f, "ident {callsign} {}", category.as_deref().unwrap_or(""))
            }
            Kind::AirbornePosition {
                altitude_ft, odd, ..
            } => {
                write!(f, "pos {} ", if *odd { "odd" } else { "even" })?;
                match altitude_ft {
                    Some(a) => write!(f, "alt {a} ft"),
                    None => write!(f, "alt ?"),
                }
            }
            Kind::Velocity {
                speed_kt,
                track_deg,
                vrate_fpm,
            } => write!(
                f,
                "vel {:?} kt, track {:?}, vrate {:?} fpm",
                speed_kt.map(|v| v.round()),
                track_deg.map(|v| v.round()),
                vrate_fpm
            ),
            Kind::Squawk { squawk } => write!(f, "squawk {squawk:04o}"),
            Kind::Other { type_code } => write!(f, "TC{type_code}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::from_hex;

    fn dec(hex: &str) -> Message {
        let v = from_hex(hex);
        let mut frame = [0u8; 14];
        frame.copy_from_slice(&v);
        decode(&frame).unwrap()
    }

    #[test]
    fn decodes_squawk_field() {
        // Identity reply 2A00516D492B80 (The 1090MHz Riddle / pyModeS): squawk 0356
        assert_eq!(squawk(0x51, 0x6D), 0o356);
        // TC 28, subtype 1 with the same field
        let msg = dec("8D4840D6E1116D00000000000000");
        assert_eq!(msg.kind, Kind::Squawk { squawk: 0o356 });
    }

    #[test]
    fn decodes_identification() {
        let msg = dec("8D4840D6202CC371C32CE0576098");
        assert_eq!(msg.icao, 0x4840D6);
        assert_eq!(
            msg.kind,
            Kind::Identification {
                callsign: "KLM1023".into(),
                category: None
            }
        );
    }

    #[test]
    fn decodes_category() {
        // TC 4 (set A), field 7 = rotorcraft; `decode` does not check the CRC.
        let msg = dec("8D4840D6272CC371C32CE0576098");
        assert!(matches!(msg.kind, Kind::Identification { category: Some(c), .. } if c == "A7"));
    }

    #[test]
    fn decodes_position_fields() {
        let msg = dec("8D40621D58C382D690C8AC2863A7");
        assert_eq!(
            msg.kind,
            Kind::AirbornePosition {
                altitude_ft: Some(38000),
                odd: false,
                lat_cpr: 93000,
                lon_cpr: 51372
            }
        );
    }

    #[test]
    fn decodes_velocity() {
        let msg = dec("8D485020994409940838175B284F");
        match msg.kind {
            Kind::Velocity {
                speed_kt,
                track_deg,
                vrate_fpm,
            } => {
                assert!((speed_kt.unwrap() - 159.2).abs() < 0.1);
                assert!((track_deg.unwrap() - 182.88).abs() < 0.05);
                assert_eq!(vrate_fpm, Some(-832));
            }
            other => panic!("unexpected: {other:?}"),
        }
    }
}
