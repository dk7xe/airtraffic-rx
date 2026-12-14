//! OGN-Positionspaket: Kopfwort (4 Bytes) + 16 Bytes Daten (mit TEA ohne Schlüssel
//! verwürfelt) + 6 Bytes FEC. Wörter sind little-endian.

const DELTA: u32 = 0x9E37_79B9;
const LOOPS: u32 = 8;

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub address: u32,
    /// 0 = zufällig, 1 = ICAO, 2 = FLARM, 3 = OGN
    pub address_type: u8,
    pub lat: f64,
    pub lon: f64,
    pub alt_m: i32,
    pub speed_ms: f64,
    pub track_deg: f64,
    pub climb_ms: f64,
    /// Entsprechende ADS-B-Kategorie, damit Karte und Display sie gleich darstellen
    pub category: Option<&'static str>,
}

/// FLARM/OGN-Luftfahrzeugtyp 0-15 -> ADS-B-Kategorie.
fn category(aircraft_type: u8) -> Option<&'static str> {
        Some(match aircraft_type {
            1 => "B1",           // Segelflugzeug
            2 | 5 | 8 => "A1",   // Schlepp-, Absetz-, Motorflugzeug
            3 => "A7",           // Hubschrauber
            4 => "B3",           // Fallschirm
            6 | 7 => "B4",       // Hängegleiter, Gleitschirm
            9 => "A2",           // Jet
            11 | 12 => "B2",     // Ballon, Luftschiff
            13 => "B6",          // Drohne
            _ => return None,
        })
}

fn dewhiten(v0: &mut u32, v1: &mut u32) {
    let mut sum = DELTA.wrapping_mul(LOOPS);
    for _ in 0..LOOPS {
        *v1 = v1.wrapping_sub((*v0 << 4) ^ v0.wrapping_add(sum) ^ (*v0 >> 5));
        *v0 = v0.wrapping_sub((*v1 << 4) ^ v1.wrapping_add(sum) ^ (*v1 >> 5));
        sum = sum.wrapping_sub(DELTA);
    }
}

/// Zahl mit variabler Auflösung: `bits` Mantissenbits, darüber 2 Bits Bereich.
fn vr_decode(value: u32, bits: u32) -> u32 {
    let thres = 1 << bits;
    let range = value >> bits;
    let m = value & (thres - 1);
    match range {
        0 => m,
        1 => thres + 1 + (m << 1),
        2 => 3 * thres + 2 + (m << 2),
        _ => 7 * thres + 4 + (m << 3),
    }
}

/// Vorzeichenbehaftete Variante: Bit `bits + 2` ist das Vorzeichen.
fn signed_vr_decode(value: u32, bits: u32) -> i32 {
    let sign = 1 << (bits + 2);
    let magnitude = vr_decode(value & (sign - 1), bits) as i32;
    if value & sign != 0 {
        -magnitude
    } else {
        magnitude
    }
}

pub(crate) fn signed24(value: u32) -> i32 {
    ((value << 8) as i32) >> 8
}

/// Dekodiert einen FEC-geprüften Frame. `None` für Status-, verschlüsselte oder
/// ungültige Pakete und Pakete ohne GPS-Fix.
pub fn decode(frame: &[u8]) -> Option<Report> {
    if frame.len() < 20 {
        return None;
    }
    let mut w: [u32; 5] =
        std::array::from_fn(|i| u32::from_le_bytes(frame[4 * i..4 * i + 4].try_into().unwrap()));
    let header = w[0];
    let non_position = header >> 26 & 1 != 0;
    let parity_ok = (header & 0x0FFF_FFFF).count_ones() % 2 == 0;
    let encrypted = header >> 30 & 1 != 0;
    if non_position || !parity_ok || encrypted {
        return None;
    }

    let [_, d0, d1, d2, d3] = &mut w;
    dewhiten(d0, d1);
    dewhiten(d2, d3);
    let (d0, d1, d2, d3) = (*d0, *d1, *d2, *d3);

    let time = d0 >> 24 & 0x3F;
    let fix_quality = d0 >> 30;
    if fix_quality == 0 || time >= 60 {
        return None;
    }
    // Einheit der Koordinaten: 0,0001 Bogenminuten
    let lat = ((signed24(d0 & 0xFF_FFFF) << 3) + 4) as f64 / 600_000.0;
    let lon = ((signed24(d1 & 0xFF_FFFF) << 4) + 8) as f64 / 600_000.0;
    if lat.abs() > 90.0 || lon.abs() > 180.0 {
        return None;
    }

    Some(Report {
        address: header & 0xFF_FFFF,
        address_type: (header >> 24 & 3) as u8,
        lat,
        lon,
        alt_m: vr_decode(d2 & 0x3FFF, 12) as i32,
        speed_ms: vr_decode(d2 >> 14 & 0x3FF, 8) as f64 * 0.1,
        track_deg: (d3 & 0x3FF) as f64 * 360.0 / 1024.0,
        climb_ms: signed_vr_decode(d3 >> 10 & 0x1FF, 6) as f64 * 0.1,
        category: category((d3 >> 20 & 0x0F) as u8),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whiten(v0: &mut u32, v1: &mut u32) {
        let mut sum = 0u32;
        for _ in 0..LOOPS {
            sum = sum.wrapping_add(DELTA);
            *v0 = v0.wrapping_add((*v1 << 4) ^ v1.wrapping_add(sum) ^ (*v1 >> 5));
            *v1 = v1.wrapping_add((*v0 << 4) ^ v0.wrapping_add(sum) ^ (*v0 >> 5));
        }
    }

    /// Kodierer der Referenz für die variable Auflösung.
    fn vr_encode(value: u32, bits: u32) -> u32 {
        let t = 1 << bits;
        if value < t {
            value
        } else if value < 3 * t {
            t | ((value - t) >> 1)
        } else if value < 7 * t {
            2 * t | ((value - 3 * t) >> 2)
        } else if value < 15 * t {
            3 * t | ((value - 7 * t) >> 3)
        } else {
            4 * t - 1
        }
    }

    #[test]
    fn variable_resolution_roundtrip() {
        for v in 0..15 * 256 {
            let back = vr_decode(vr_encode(v, 8), 8);
            assert!(back.abs_diff(v) <= 4, "{v} -> {back}");
        }
    }

    #[test]
    fn decodes_position() {
        let lat_field = (48 * 600_000 / 8) as u32;
        let lon_field = ((-(11 * 600_000) / 16) as u32) & 0xFF_FFFF;
        let mut header = 0x00AB_CDEFu32 | (3 << 24);
        if header.count_ones() % 2 != 0 {
            header |= 1 << 27;
        }
        let mut d = [
            lat_field | (30 << 24) | (1 << 30),
            lon_field,
            vr_encode(1500, 12) | (vr_encode(300, 8) << 14),
            256 | (1 << 20),
        ];
        let [d0, d1, d2, d3] = &mut d;
        whiten(d0, d1);
        whiten(d2, d3);
        let mut frame = [0u8; 26];
        frame[..4].copy_from_slice(&header.to_le_bytes());
        for (i, w) in d.iter().enumerate() {
            frame[4 + 4 * i..8 + 4 * i].copy_from_slice(&w.to_le_bytes());
        }

        let r = decode(&frame).unwrap();
        assert_eq!((r.address, r.address_type), (0xAB_CDEF, 3));
        assert!((r.lat - 48.0).abs() < 1e-4 && (r.lon + 11.0).abs() < 1e-4);
        assert_eq!(r.alt_m, 1500);
        assert!((r.speed_ms - 30.0).abs() < 0.5);
        assert_eq!(r.track_deg, 90.0);
        assert_eq!(r.category, Some("B1"));
    }
}
