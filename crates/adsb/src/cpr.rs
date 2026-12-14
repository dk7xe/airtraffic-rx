//! CPR position decoding (Compact Position Reporting), global from an even/odd pair.

use std::f64::consts::PI;

const NZ: f64 = 15.0;

/// Number of longitude zones at latitude `lat`.
pub fn nl(lat: f64) -> u32 {
    let lat = lat.abs();
    if lat == 0.0 {
        return 59;
    }
    if lat == 87.0 {
        return 2;
    }
    if lat > 87.0 {
        return 1;
    }
    let a = 1.0 - (1.0 - (PI / (2.0 * NZ)).cos()) / lat.to_radians().cos().powi(2);
    (2.0 * PI / a.acos()).floor() as u32
}

/// Global decoding. `even`/`odd` are (lat_cpr, lon_cpr) with 17 bits each.
/// `odd_newer`: the odd frame is the more recent one. Returns (latitude, longitude) in
/// degrees, or `None` if the frames lie in different longitude zone bands.
pub fn decode_global(even: (u32, u32), odd: (u32, u32), odd_newer: bool) -> Option<(f64, f64)> {
    const SCALE: f64 = 131072.0; // 2^17
    let (lat0, lon0) = (even.0 as f64 / SCALE, even.1 as f64 / SCALE);
    let (lat1, lon1) = (odd.0 as f64 / SCALE, odd.1 as f64 / SCALE);

    let d_lat0 = 360.0 / 60.0;
    let d_lat1 = 360.0 / 59.0;

    let j = (59.0 * lat0 - 60.0 * lat1 + 0.5).floor();
    let mut lat_e = d_lat0 * (j.rem_euclid(60.0) + lat0);
    let mut lat_o = d_lat1 * (j.rem_euclid(59.0) + lat1);
    if lat_e >= 270.0 {
        lat_e -= 360.0;
    }
    if lat_o >= 270.0 {
        lat_o -= 360.0;
    }
    if !(-90.0..=90.0).contains(&lat_e) || !(-90.0..=90.0).contains(&lat_o) {
        return None;
    }

    let nl_e = nl(lat_e);
    if nl_e != nl(lat_o) {
        return None;
    }

    let (lat, lon_cpr, n_i) = if odd_newer {
        (lat_o, lon1, (nl_e.saturating_sub(1)).max(1))
    } else {
        (lat_e, lon0, nl_e.max(1))
    };
    let d_lon = 360.0 / n_i as f64;
    let m = (lon0 * (nl_e as f64 - 1.0) - lon1 * nl_e as f64 + 0.5).floor();
    let mut lon = d_lon * (m.rem_euclid(n_i as f64) + lon_cpr);
    if lon >= 180.0 {
        lon -= 360.0;
    }
    Some((lat, lon))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nl_values() {
        assert_eq!(nl(0.0), 59);
        assert_eq!(nl(52.25), 36);
        assert_eq!(nl(87.5), 1);
    }

    #[test]
    fn global_decode_even_newer() {
        // Well-known example (The 1090MHz Riddle): 52.2572, 3.91937
        let (lat, lon) = decode_global((93000, 51372), (74158, 50194), false).unwrap();
        assert!((lat - 52.2572).abs() < 1e-3, "lat={lat}");
        assert!((lon - 3.91937).abs() < 1e-3, "lon={lon}");
    }

    #[test]
    fn global_decode_odd_newer_is_close() {
        let (lat, lon) = decode_global((93000, 51372), (74158, 50194), true).unwrap();
        assert!((lat - 52.2657).abs() < 0.02, "lat={lat}");
        assert!((lon - 3.9389).abs() < 0.02, "lon={lon}");
    }
}
