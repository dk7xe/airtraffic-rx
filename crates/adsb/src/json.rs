//! `aircraft.json` im readsb/dump1090-Format (z. B. für tar1090).

use crate::track::TrackManager;
use std::fmt::Write;

/// `unix_now`: Wanduhrzeit in Sekunden; `stream_now`: Stream-Zeit (für das `seen`-Alter).
pub fn aircraft_json(tm: &TrackManager, unix_now: f64, stream_now: f64, total_messages: u64) -> String {
    let mut s = String::new();
    let _ = write!(
        s,
        "{{\"now\":{unix_now:.1},\"messages\":{total_messages},\"aircraft\":["
    );
    let mut first = true;
    for t in tm.iter() {
        if !first {
            s.push(',');
        }
        first = false;
        let _ = write!(s, "{{\"hex\":\"{:06x}\"", t.icao);
        if let Some(c) = &t.callsign {
            // Callsigns bestehen nur aus A-Z, 0-9 und Leerzeichen: kein Escaping nötig.
            let _ = write!(s, ",\"flight\":\"{c:<8}\"");
        }
        if let Some(q) = t.squawk {
            let _ = write!(s, ",\"squawk\":\"{q:04o}\"");
        }
        if let Some(c) = &t.category {
            let _ = write!(s, ",\"category\":\"{c}\"");
        }
        if let Some(a) = t.altitude_ft {
            let _ = write!(s, ",\"alt_baro\":{a}");
        }
        if let Some(v) = t.speed_kt {
            let _ = write!(s, ",\"gs\":{v:.1}");
        }
        if let Some(v) = t.track_deg {
            let _ = write!(s, ",\"track\":{v:.1}");
        }
        if let Some(v) = t.vrate_fpm {
            let _ = write!(s, ",\"baro_rate\":{v}");
        }
        if let (Some(la), Some(lo)) = (t.lat, t.lon) {
            let _ = write!(s, ",\"lat\":{la:.5},\"lon\":{lo:.5}");
        }
        if t.signal > 0 {
            // dBFS: die Pulsstärke ist der Betrag des IQ-Werts mal 360 / 256.
            let full_scale = 127.5 * 360.0 / 256.0;
            let _ = write!(s, ",\"rssi\":{:.1}", 20.0 * (t.signal as f64 / full_scale).log10());
        }
        let _ = write!(
            s,
            ",\"messages\":{},\"seen\":{:.1}}}",
            t.messages,
            (stream_now - t.last_seen).max(0.0)
        );
    }
    s.push_str("]}");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::decode;
    use crate::from_hex;

    #[test]
    fn contains_callsign() {
        let mut fr = [0u8; 14];
        fr.copy_from_slice(&from_hex("8D4840D6202CC371C32CE0576098"));
        let mut tm = TrackManager::new();
        tm.update(&decode(&fr).unwrap(), 0.0);
        let j = aircraft_json(&tm, 1000.0, 1.0, 1);
        assert!(j.contains("\"hex\":\"4840d6\""));
        assert!(j.contains("\"flight\":\"KLM1023 \""));
        assert!(j.starts_with("{\"now\":1000.0,"));
    }
}
