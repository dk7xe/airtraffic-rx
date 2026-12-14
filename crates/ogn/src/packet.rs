//! OGN position packet: header word (4 bytes) + 16 bytes of data (scrambled with TEA
//! without a key) + 6 bytes of FEC. Words are little-endian.

const DELTA: u32 = 0x9E37_79B9;
const LOOPS: u32 = 8;

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub address: u32,
    /// 0 = random, 1 = ICAO, 2 = FLARM, 3 = OGN
    pub address_type: u8,
    pub lat: f64,
    pub lon: f64,
    pub alt_m: i32,
    /// `None` = reported as unavailable by the sender (also applies to track and climb)
    pub speed_ms: Option<f64>,
    pub track_deg: Option<f64>,
    pub climb_ms: Option<f64>,
    /// Matching ADS-B category, so that map and display show them in the same way
    pub category: Option<&'static str>,
    pub details: Details,
}

/// Information that only one of the two protocols provides.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Details {
    Ogn {
        /// 0 = received directly, otherwise the number of relays
        relay: u8,
        /// turn rate in degrees per second
        turn_dps: Option<f64>,
        /// dilution of precision of the GPS fix (DOP); `None` = not sent
        dop: Option<f64>,
        /// 1 = GPS, 2 = differential GPS, 0 = not stated
        fix_quality: u8,
        fix_3d: bool,
        /// standard pressure altitude minus GPS altitude
        baro_diff_m: Option<i32>,
    },
    /// The numbers are the codes from ADS-L 4 SRD-860, section G.1.
    Adsl {
        flight_state: u8,
        emergency: u8,
        /// source integrity level (SIL) and system design assurance (SDA)
        sil: u8,
        sda: u8,
        /// navigation integrity category (NIC)
        nic: u8,
        /// accuracy: horizontal, vertical, velocity
        h_acc: u8,
        v_acc: u8,
        vel_acc: u8,
    },
}

/// FLARM/OGN aircraft type 0-15 -> ADS-B category.
fn category(aircraft_type: u8) -> Option<&'static str> {
        Some(match aircraft_type {
            1 => "B1",           // glider
            2 | 5 | 8 => "A1",   // tow plane, drop plane, powered aircraft
            3 => "A7",           // helicopter
            4 => "B3",           // parachute
            6 | 7 => "B4",       // hang glider, paraglider
            9 => "A2",           // Jet
            11 | 12 => "B2",     // balloon, airship
            13 => "B6",          // drone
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

/// Number with variable resolution: `bits` mantissa bits, 2 range bits above them.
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

/// Signed variant: bit `bits + 2` is the sign.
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

/// Decodes a FEC-checked frame. `None` for status, encrypted or invalid packets
/// and for packets without a GPS fix.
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
    // Some senders (SoftRF) never set the fix quality, so a quality of 0 only counts as
    // "no GPS fix" if there is no position either.
    let no_position = d0 & 0xFF_FFFF == 0 && d1 & 0xFF_FFFF == 0;
    if time >= 60 || (fix_quality == 0 && no_position) {
        return None;
    }
    // unit of the coordinates: 0.0001 arc minutes
    let lat = ((signed24(d0 & 0xFF_FFFF) << 3) + 4) as f64 / 600_000.0;
    let lon = ((signed24(d1 & 0xFF_FFFF) << 4) + 8) as f64 / 600_000.0;
    if lat.abs() > 90.0 || lon.abs() > 180.0 {
        return None;
    }

    // Turn rate and climb: a sign without a magnitude means "not available".
    let turn = d2 >> 24;
    let climb = d3 >> 10 & 0x1FF;
    // Altitude difference: 9 bits, the top one is inverted and kept in a separate field.
    let (baro_msb, baro_low) = (d1 >> 30 & 1 != 0, (d3 >> 24) as i32);
    let baro_diff_m =
        (baro_msb || baro_low != 0).then(|| if baro_msb { baro_low } else { baro_low - 256 });

    Some(Report {
        address: header & 0xFF_FFFF,
        address_type: (header >> 24 & 3) as u8,
        lat,
        lon,
        alt_m: vr_decode(d2 & 0x3FFF, 12) as i32,
        speed_ms: Some(vr_decode(d2 >> 14 & 0x3FF, 8) as f64 * 0.1),
        track_deg: Some((d3 & 0x3FF) as f64 * 360.0 / 1024.0),
        climb_ms: (climb != 0x100).then(|| signed_vr_decode(climb, 6) as f64 * 0.1),
        category: category((d3 >> 20 & 0x0F) as u8),
        details: Details::Ogn {
            relay: (header >> 28 & 3) as u8,
            turn_dps: (turn != 0x80).then(|| signed_vr_decode(turn, 5) as f64 * 0.1),
            // The highest code means "unknown".
            dop: (d1 >> 24 & 0x3F != 0x3F)
                .then(|| (10 + vr_decode(d1 >> 24 & 0x3F, 4)) as f64 * 0.1),
            fix_quality: fix_quality as u8,
            fix_3d: d1 >> 31 != 0,
            baro_diff_m,
        },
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

    /// Encoder of the reference for the variable resolution.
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

    /// SoftRF leaves the fix quality at 0 and the DOP at "unknown".
    #[test]
    fn accepts_position_without_fix_quality() {
        let frame = |lat: u32| {
            let mut header = 0x0094_A156u32 | (3 << 24);
            if header.count_ones() % 2 != 0 {
                header |= 1 << 27;
            }
            let mut d = [lat | (30 << 24), 0x3F << 24, 100, 15 << 20];
            let [d0, d1, d2, d3] = &mut d;
            whiten(d0, d1);
            whiten(d2, d3);
            let mut frame = [0u8; 26];
            frame[..4].copy_from_slice(&header.to_le_bytes());
            for (i, w) in d.iter().enumerate() {
                frame[4 + 4 * i..8 + 4 * i].copy_from_slice(&w.to_le_bytes());
            }
            frame
        };
        let r = decode(&frame((48 * 600_000 / 8) as u32)).unwrap();
        assert!((r.lat - 48.0).abs() < 1e-4);
        assert!(matches!(
            r.details,
            Details::Ogn {
                dop: None,
                fix_quality: 0,
                ..
            }
        ));
        // without a position it is still a packet without a GPS fix
        assert_eq!(decode(&frame(0)), None);
    }

    #[test]
    fn decodes_position() {
        let lat_field = (48 * 600_000 / 8) as u32;
        let lon_field = ((-(11 * 600_000) / 16) as u32) & 0xFF_FFFF;
        let mut header = 0x00AB_CDEFu32 | (3 << 24);
        if header.count_ones() % 2 != 0 {
            header |= 1 << 27;
        }
        // DOP 2.0; 3D fix; turn rate +3.0 deg/s; pressure altitude 56 m below GPS
        let mut d = [
            lat_field | (30 << 24) | (1 << 30),
            lon_field | (10 << 24) | (1 << 31),
            vr_encode(1500, 12) | (vr_encode(300, 8) << 14) | (vr_encode(30, 5) << 24),
            256 | (1 << 20) | (200 << 24),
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
        assert!((r.speed_ms.unwrap() - 30.0).abs() < 0.5);
        assert_eq!(r.track_deg, Some(90.0));
        assert_eq!(r.category, Some("B1"));
        let Details::Ogn {
            relay,
            turn_dps,
            dop,
            fix_quality,
            fix_3d,
            baro_diff_m,
        } = r.details
        else {
            panic!("no OGN details")
        };
        assert_eq!((relay, fix_quality, fix_3d), (0, 1, true));
        assert!((turn_dps.unwrap() - 3.0).abs() < 0.2);
        assert!((dop.unwrap() - 2.0).abs() < 1e-9);
        assert_eq!(baro_diff_m, Some(-56));
    }
}
