//! SBS-1/BaseStation-Textformat (TCP, üblicherweise Port 30003).

use crate::decode::{Kind, Message};
use crate::track::Track;

fn base(kind: u8, t: &Track) -> Vec<String> {
    let mut f = vec![String::new(); 22];
    f[0] = "MSG".into();
    f[1] = kind.to_string();
    f[2] = "1".into();
    f[3] = "1".into();
    f[4] = format!("{:06X}", t.icao);
    f[5] = "1".into();
    f
}

fn join(f: Vec<String>) -> String {
    let mut s = f.join(",");
    s.push_str("\r\n");
    s
}

/// Erzeugt die SBS-Zeile zur gerade verarbeiteten Nachricht (Track bereits aktualisiert).
/// Datum/Zeit-Felder bleiben leer.
pub fn format(msg: &Message, t: &Track) -> Option<String> {
    match &msg.kind {
        Kind::Identification { callsign, .. } => {
            let mut f = base(1, t);
            f[10] = callsign.clone();
            Some(join(f))
        }
        Kind::AirbornePosition { .. } => {
            let (lat, lon) = (t.lat?, t.lon?);
            let mut f = base(3, t);
            if let Some(a) = t.altitude_ft {
                f[11] = a.to_string();
            }
            f[14] = format!("{lat:.5}");
            f[15] = format!("{lon:.5}");
            Some(join(f))
        }
        Kind::Velocity { .. } => {
            let mut f = base(4, t);
            if let (Some(s), Some(h)) = (t.speed_kt, t.track_deg) {
                f[12] = format!("{}", s.round() as i32);
                f[13] = format!("{}", h.round() as i32);
            }
            if let Some(v) = t.vrate_fpm {
                f[16] = v.to_string();
            }
            Some(join(f))
        }
        Kind::Other { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::decode;
    use crate::from_hex;
    use crate::track::TrackManager;

    #[test]
    fn ident_line() {
        let mut fr = [0u8; 14];
        fr.copy_from_slice(&from_hex("8D4840D6202CC371C32CE0576098"));
        let msg = decode(&fr).unwrap();
        let mut tm = TrackManager::new();
        let t = tm.update(&msg, 0.0);
        let line = format(&msg, t).unwrap();
        assert!(line.starts_with("MSG,1,1,1,4840D6,1,,,,,KLM1023,"));
        assert_eq!(line.matches(',').count(), 21);
        assert!(line.ends_with("\r\n"));
    }
}
