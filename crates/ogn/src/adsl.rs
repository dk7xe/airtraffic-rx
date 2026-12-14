//! ADS-L (SRD860), Traffic-Payload auf dem M-Band: Netzwerkkopf + 20 Bytes Daten
//! (XXTEA mit Nullschlüssel) + CRC24 (entspricht der Mode-S-CRC).
//! Aufbau nach EASA "ADS-L 4 SRD-860", Issue 2.

use crate::packet::{signed24, Details, Report};
use adsb::crc::crc24;

pub const FRAME_BYTES: usize = 24;

const DELTA: u32 = 0x9E37_79B9;
const ROUNDS: u32 = 6;
const WORDS: usize = 5;
/// Grad je Einheit der Referenz-Winkeldarstellung
/// Auflösung je Grad (Subpart G.1.5)
const LAT_PER_DEG: f64 = 93_206.0;
const LON_PER_DEG: f64 = 46_603.0;
/// Kennzeichen "keine Position"
const NO_POSITION: u32 = 0x80_0000;

/// Exponentielle Kodierung (G.1.6): 2 Bit Exponent, `bits` Bit Basis. Anders als
/// bei OGN wird nicht auf die Intervallmitte gerundet.
fn exp_decode(value: u32, bits: u32) -> u32 {
    let exponent = value >> bits & 3;
    let base = value & ((1 << bits) - 1);
    (((1 << bits) + base) << exponent) - (1 << bits)
}

/// Mit Vorzeichenbit über dem Exponenten.
fn signed_exp_decode(value: u32, bits: u32) -> i32 {
    let magnitude = exp_decode(value, bits) as i32;
    if value >> (bits + 2) & 1 != 0 {
        -magnitude
    } else {
        magnitude
    }
}

fn mx(y: u32, z: u32, sum: u32) -> u32 {
    (((z >> 5) ^ (y << 2)).wrapping_add((y >> 3) ^ (z << 4))) ^ ((sum ^ y).wrapping_add(z))
}

fn descramble(v: &mut [u32; WORDS]) {
    let mut sum = DELTA.wrapping_mul(ROUNDS);
    let mut y = v[0];
    for _ in 0..ROUNDS {
        for p in (1..WORDS).rev() {
            v[p] = v[p].wrapping_sub(mx(y, v[p - 1], sum));
            y = v[p];
        }
        v[0] = v[0].wrapping_sub(mx(y, v[WORDS - 1], sum));
        y = v[0];
        sum = sum.wrapping_sub(DELTA);
    }
}

/// ADS-L-Luftfahrzeugkategorie (G.1.3) -> ADS-B-Kategorie für Karte und Display.
fn category(code: u8) -> Option<&'static str> {
    Some(match code {
        1 => "A1",           // leichtes Flächenflugzeug
        2 => "A3",           // Flächenflugzeug ab 7 t
        3 | 10 | 15 => "A7", // Hubschrauber, Tragschrauber
        4 => "B1",           // Segelflugzeug
        5 => "B2",           // leichter als Luft
        6 | 7 | 16 | 17 => "B4", // Ultraleicht, Hänge-/Gleitschirm, Motorschirm
        8 => "B3",           // Fallschirmspringer
        11..=13 => "B6",     // Drohne
        _ => return None,
    })
}

/// Prüft CRC, entschlüsselt und dekodiert eine Positionsmeldung.
pub fn decode(frame: &[u8]) -> Option<Report> {
    if frame.len() != FRAME_BYTES || crc24(frame) != 0 || frame.iter().all(|&b| b == 0) {
        return None;
    }
    let key = (frame[0] >> 5) & 3;
    let mut words: [u32; WORDS] = std::array::from_fn(|i| {
        u32::from_le_bytes(frame[1 + 4 * i..5 + 4 * i].try_into().unwrap())
    });
    match key {
        0 => descramble(&mut words),
        3 => {} // unverschlüsselt
        _ => return None,
    }
    let mut p = [0u8; 4 * WORDS];
    for (i, w) in words.iter().enumerate() {
        p[4 * i..4 * i + 4].copy_from_slice(&w.to_le_bytes());
    }
    if p[0] != 0x02 {
        return None; // nur iConspicuity
    }

    let address_word = u32::from_le_bytes(p[1..5].try_into().unwrap());
    let u24 = |at: usize| p[at] as u32 | (p[at + 1] as u32) << 8 | (p[at + 2] as u32) << 16;
    let (raw_lat, raw_lon) = (u24(7), u24(10));
    let lat = signed24(raw_lat) as f64 / LAT_PER_DEG;
    let lon = signed24(raw_lon) as f64 / LON_PER_DEG;
    let speed = p[13];
    let alt = p[14] as u32 | ((p[15] & 0x3F) as u32) << 8;
    let climb = (p[15] >> 6) as u32 | ((p[16] & 0x7F) as u32) << 2;
    let track = (p[16] >> 7) as u32 | (p[17] as u32) << 1;

    // Ohne gültige Position oder Höhe ist die Meldung für die Karte nutzlos.
    if raw_lat == NO_POSITION
        || raw_lon == NO_POSITION
        || (lat == 0.0 && lon == 0.0)
        || lat.abs() > 90.0 || lon.abs() > 180.0 || alt == 0x3FFF {
        return None;
    }

    Some(Report {
        address: address_word >> 6 & 0xFF_FFFF,
        address_type: p[1] & 0x3F,
        lat,
        lon,
        alt_m: exp_decode(alt, 12) as i32 - 320,
        speed_ms: (speed != 0xFF).then(|| exp_decode(speed as u32, 6) as f64 * 0.25),
        // Laut G.1.10 ist der Kurs ohne Bewegung ungültig.
        track_deg: (speed != 0 && speed != 0xFF).then(|| track as f64 * 360.0 / 512.0),
        climb_ms: (climb != 0x1FF).then(|| signed_exp_decode(climb, 6) as f64 * 0.125),
        category: category(p[6] & 0x1F),
        details: Details::Adsl {
            flight_state: p[5] >> 6,
            emergency: p[6] >> 5,
            sil: p[18] & 3,
            sda: p[18] >> 2 & 3,
            nic: p[18] >> 4,
            h_acc: p[19] & 7,
            v_acc: p[19] >> 3 & 3,
            vel_acc: p[19] >> 5 & 3,
        },
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn scramble(v: &mut [u32; WORDS]) {
        let mut sum = 0u32;
        let mut z = v[WORDS - 1];
        for _ in 0..ROUNDS {
            sum = sum.wrapping_add(DELTA);
            for p in 0..WORDS - 1 {
                v[p] = v[p].wrapping_add(mx(v[p + 1], z, sum));
                z = v[p];
            }
            v[WORDS - 1] = v[WORDS - 1].wrapping_add(mx(v[0], z, sum));
            z = v[WORDS - 1];
        }
    }

    /// Testpaket: 48° N, 11° O, 1000 m, Segelflugzeug.
    pub(crate) fn sample_frame() -> [u8; FRAME_BYTES] {
        let mut p = [0u8; 20];
        p[0] = 0x02;
        p[1..5].copy_from_slice(&((0xABCDEFu32 << 6) | 7).to_le_bytes());
        p[5] = 2 << 6; // in der Luft
        p[6] = 4 | (1 << 5); // Segelflugzeug, kein Notfall
        p[18] = 9 << 4; // NIC 9
        p[19] = 6 | (2 << 3) | (3 << 5); // Genauigkeiten
        let lat = (48.0 * LAT_PER_DEG).round() as u32;
        let lon = (11.0 * LON_PER_DEG).round() as u32;
        p[7..10].copy_from_slice(&lat.to_le_bytes()[..3]);
        p[10..13].copy_from_slice(&lon.to_le_bytes()[..3]);
        p[13] = 40; // 10 m/s
        // 1000 m + 320 = 1320 liegt im ersten Bereich (< 4096)
        p[14] = (1320u32 & 0xFF) as u8;
        p[15] = (1320u32 >> 8) as u8;
        p[17] = 64; // Track 128 von 512 = 90 Grad

        let mut words: [u32; WORDS] =
            std::array::from_fn(|i| u32::from_le_bytes(p[4 * i..4 * i + 4].try_into().unwrap()));
        scramble(&mut words);
        let mut frame = [0u8; FRAME_BYTES];
        for (i, w) in words.iter().enumerate() {
            frame[1 + 4 * i..5 + 4 * i].copy_from_slice(&w.to_le_bytes());
        }
        let crc = crc24(&frame[..21]);
        frame[21..].copy_from_slice(&crc.to_be_bytes()[1..]);
        frame
    }

    /// Beispielwerte aus der Spezifikation (G.1.7 bis G.1.9)
    #[test]
    fn specification_examples() {
        let altitude = |v| exp_decode(v, 12) as i32 - 320;
        assert_eq!([altitude(0), altitude(0x0140), altitude(0x0528)], [-320, 0, 1000]);
        assert_eq!(altitude(0x3FFE), 61104);
        let speed = |v| exp_decode(v, 6) as f64 * 0.25;
        assert_eq!([speed(0x01), speed(0x03), speed(0xC4), speed(0xFE)], [0.25, 0.75, 120.0, 236.0]);
        let climb = |v| signed_exp_decode(v, 6) as f64 * 0.125;
        assert_eq!([climb(0x001), climb(0x101), climb(0x048), climb(0x148)], [0.125, -0.125, 10.0, -10.0]);
        assert_eq!([climb(0x0FF), climb(0x1FE)], [119.0, -118.0]);
    }

    #[test]
    fn decodes_position() {
        let r = decode(&sample_frame()).unwrap();
        assert_eq!((r.address, r.address_type), (0xAB_CDEF, 7));
        assert!((r.lat - 48.0).abs() < 1e-4 && (r.lon - 11.0).abs() < 1e-4);
        assert_eq!((r.alt_m, r.category), (1000, Some("B1")));
        assert_eq!((r.speed_ms, r.track_deg), (Some(10.0), Some(90.0)));
        assert_eq!(
            r.details,
            Details::Adsl {
                flight_state: 2,
                emergency: 1,
                sil: 0,
                sda: 0,
                nic: 9,
                h_acc: 6,
                v_acc: 2,
                vel_acc: 3,
            }
        );
    }

    #[test]
    fn rejects_damaged_frame() {
        let mut f = sample_frame();
        f[5] ^= 1;
        assert_eq!(decode(&f), None);
    }
}
