//! NMEA-Auswertung eines seriellen/USB-GPS-Empfängers (z. B. u-blox 6).

use crate::Shared;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::process::Command;
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct GpsFix {
    /// Gerät geöffnet
    pub connected: bool,
    /// GGA-Qualität: 0 = kein Fix, 1 = GPS, 2 = DGPS
    pub quality: u8,
    /// GSA-Modus: 2 = 2D, 3 = 3D
    pub mode: u8,
    pub satellites_used: u32,
    pub satellites_view: u32,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub alt_m: Option<f64>,
}

fn checksum_ok(line: &str) -> Option<&str> {
    let body = line.trim().strip_prefix('$')?;
    let (data, sum) = body.split_once('*')?;
    let expected = u8::from_str_radix(sum, 16).ok()?;
    (data.bytes().fold(0, |a, b| a ^ b) == expected).then_some(data)
}

/// Wandelt `ddmm.mmmm` + Himmelsrichtung in Dezimalgrad um.
fn degrees(value: &str, hemisphere: &str) -> Option<f64> {
    let v: f64 = value.parse().ok()?;
    let deg = (v / 100.0).floor();
    let result = deg + (v - deg * 100.0) / 60.0;
    Some(if hemisphere == "S" || hemisphere == "W" {
        -result
    } else {
        result
    })
}

/// Übernimmt einen NMEA-Satz (GGA, GSA, GSV) in `fix`. Andere Sätze werden ignoriert.
pub fn parse_sentence(line: &str, fix: &mut GpsFix) {
    let Some(data) = checksum_ok(line) else { return };
    let f: Vec<&str> = data.split(',').collect();
    let kind = f[0].get(2..).unwrap_or("");
    match kind {
        "GGA" if f.len() > 9 => {
            fix.quality = f[6].parse().unwrap_or(0);
            fix.satellites_used = f[7].parse().unwrap_or(0);
            if fix.quality > 0 {
                fix.lat = degrees(f[2], f[3]);
                fix.lon = degrees(f[4], f[5]);
                fix.alt_m = f[9].parse().ok();
            } else {
                fix.lat = None;
                fix.lon = None;
                fix.alt_m = None;
            }
        }
        "GSA" if f.len() > 2 => fix.mode = f[2].parse().unwrap_or(1),
        "GSV" if f.len() > 3 && f[0] == "GPGSV" => {
            fix.satellites_view = f[3].parse().unwrap_or(0);
        }
        _ => {}
    }
}

/// Sucht den GPS-Empfänger unter `/dev/serial/by-id`, sonst `/dev/ttyACM0`.
fn find_device() -> String {
    if let Ok(entries) = std::fs::read_dir("/dev/serial/by-id") {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if name.contains("gps") || name.contains("u-blox") {
                return e.path().to_string_lossy().into_owned();
            }
        }
    }
    "/dev/ttyACM0".into()
}

/// Liest das GPS in einem eigenen Thread; bei Fehlern wird neu verbunden.
pub fn spawn(shared: Shared, device: Option<String>) {
    thread::spawn(move || loop {
        let dev = device.clone().unwrap_or_else(find_device);
        // Raw-Modus ohne Echo, sonst schickt das Terminal die Daten zurück ans GPS.
        let _ = Command::new("stty")
            .args(["-F", &dev, "9600", "raw", "-echo"])
            .status();
        match File::open(&dev) {
            Ok(file) => {
                shared.lock().unwrap().gps.connected = true;
                let mut reader = BufReader::new(file);
                let mut line = Vec::new();
                loop {
                    line.clear();
                    match reader.read_until(b'\n', &mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let text = String::from_utf8_lossy(&line);
                            parse_sentence(&text, &mut shared.lock().unwrap().gps);
                        }
                    }
                }
            }
            Err(e) => log::debug!("GPS {dev}: {e}"),
        }
        shared.lock().unwrap().gps = GpsFix::default();
        thread::sleep(Duration::from_secs(5));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gga() {
        let mut fix = GpsFix::default();
        parse_sentence(
            "$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*47\r\n",
            &mut fix,
        );
        assert_eq!(fix.quality, 1);
        assert_eq!(fix.satellites_used, 8);
        assert!((fix.lat.unwrap() - 48.1173).abs() < 1e-4);
        assert!((fix.lon.unwrap() - 11.5167).abs() < 1e-4);
        assert_eq!(fix.alt_m, Some(545.4));
    }

    #[test]
    fn ignores_bad_checksum() {
        let mut fix = GpsFix::default();
        parse_sentence(
            "$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*00",
            &mut fix,
        );
        assert_eq!(fix, GpsFix::default());
    }
}
