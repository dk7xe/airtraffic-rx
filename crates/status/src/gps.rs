//! GPS-Daten von `gpsd` (JSON-Protokoll, standardmäßig 127.0.0.1:2947).

use crate::Shared;
use serde_json::Value;
use std::io::{self, BufRead, BufReader, Write};
use std::net::TcpStream;
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct GpsFix {
    /// gpsd liefert Daten vom Empfänger
    pub connected: bool,
    /// 0 = kein Fix, 1 = Fix
    pub quality: u8,
    /// gpsd-Modus: 2 = 2D, 3 = 3D
    pub mode: u8,
    pub satellites_used: u32,
    pub satellites_view: u32,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub alt_m: Option<f64>,
}

/// Übernimmt eine JSON-Zeile von gpsd (`TPV` und `SKY`); anderes wird ignoriert.
pub fn parse_report(line: &str, fix: &mut GpsFix) {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return;
    };
    match v["class"].as_str() {
        Some("TPV") => {
            fix.connected = true;
            fix.mode = v["mode"].as_u64().unwrap_or(0) as u8;
            fix.quality = u8::from(fix.mode >= 2);
            if fix.quality > 0 {
                fix.lat = v["lat"].as_f64();
                fix.lon = v["lon"].as_f64();
                // Höhe über Meeresspiegel; ältere gpsd-Versionen kennen nur `alt`.
                fix.alt_m = v["altMSL"].as_f64().or_else(|| v["alt"].as_f64());
            } else {
                fix.lat = None;
                fix.lon = None;
                fix.alt_m = None;
            }
        }
        Some("SKY") => {
            // Manche SKY-Meldungen enthalten nur DOP-Werte: dann Zähler behalten.
            if let Some(sats) = v["satellites"].as_array() {
                fix.connected = true;
                // Nur Satelliten mit Signal: gpsd listet auch solche ohne Empfang.
                fix.satellites_view = sats
                    .iter()
                    .filter(|s| s["used"] == true || s["ss"].as_f64().is_some_and(|v| v > 0.0))
                    .count() as u32;
                fix.satellites_used =
                    sats.iter().filter(|s| s["used"] == true).count() as u32;
            }
        }
        _ => {}
    }
}

fn session(address: &str, shared: &Shared) -> io::Result<()> {
    let mut stream = TcpStream::connect(address)?;
    // Kommt 10 s lang nichts, gilt der Empfänger als getrennt.
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.write_all(b"?WATCH={\"enable\":true,\"json\":true};\n")?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }
        parse_report(&line, &mut shared.lock().unwrap().gps);
    }
}

/// Liest gpsd in einem eigenen Thread; bei Fehlern wird neu verbunden.
pub fn spawn(shared: Shared, address: String) {
    thread::spawn(move || loop {
        if let Err(e) = session(&address, &shared) {
            log::debug!("gpsd {address}: {e}");
        }
        shared.lock().unwrap().gps = GpsFix::default();
        thread::sleep(Duration::from_secs(5));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_position() {
        let mut fix = GpsFix::default();
        parse_report(
            r#"{"class":"TPV","mode":3,"lat":48.1173,"lon":11.5167,"altMSL":545.4}"#,
            &mut fix,
        );
        assert!(fix.connected);
        assert_eq!(fix.quality, 1);
        assert_eq!(fix.lat, Some(48.1173));
        assert_eq!(fix.alt_m, Some(545.4));
    }

    #[test]
    fn counts_satellites_and_keeps_them_on_dop_only_report() {
        let mut fix = GpsFix::default();
        parse_report(
            r#"{"class":"SKY","satellites":[{"PRN":1,"used":true,"ss":30.0},{"PRN":2,"used":false,"ss":20.0},{"PRN":3,"used":false,"ss":0.0}]}"#,
            &mut fix,
        );
        parse_report(r#"{"class":"SKY","hdop":1.2}"#, &mut fix);
        assert_eq!((fix.satellites_used, fix.satellites_view), (1, 2));
    }

    #[test]
    fn no_fix_clears_position() {
        let mut fix = GpsFix {
            lat: Some(1.0),
            ..GpsFix::default()
        };
        parse_report(r#"{"class":"TPV","mode":1}"#, &mut fix);
        assert_eq!((fix.quality, fix.lat), (0, None));
    }
}
