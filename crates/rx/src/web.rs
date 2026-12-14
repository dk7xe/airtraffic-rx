//! Kleiner HTTP-Server: Kartenseite (`/`) und Live-Daten (`/data.json`).

use status::{Shared, Status};
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

const INDEX: &str = include_str!("web/index.html");

/// Startet den Server. `fallback` ist die Stationsposition ohne GPS-Fix.
pub fn spawn(port: u16, shared: Shared, fallback: Option<(f64, f64)>) -> io::Result<()> {
    let listener = TcpListener::bind(("0.0.0.0", port))?;
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let shared = shared.clone();
            thread::spawn(move || {
                if let Err(e) = handle(stream, &shared, fallback) {
                    log::debug!("HTTP: {e}");
                }
            });
        }
    });
    Ok(())
}

fn handle(mut stream: TcpStream, shared: &Shared, fallback: Option<(f64, f64)>) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;

    // Nur der Anfragekopf wird gelesen (höchstens 8 KiB).
    let mut request = Vec::new();
    let mut chunk = [0u8; 1024];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") && request.len() < 8192 {
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        request.extend_from_slice(&chunk[..n]);
    }
    let text = String::from_utf8_lossy(&request);
    let mut parts = text.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));

    let (code, mime, body) = if method != "GET" {
        ("405 Method Not Allowed", "text/plain", String::new())
    } else {
        match path.split('?').next().unwrap_or("") {
            "/" | "/index.html" => ("200 OK", "text/html; charset=utf-8", INDEX.to_string()),
            "/data.json" => {
                let status = shared.lock().unwrap().clone();
                ("200 OK", "application/json", data_json(&status, fallback))
            }
            _ => ("404 Not Found", "text/plain", String::new()),
        }
    };
    write!(
        stream,
        "HTTP/1.1 {code}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body.as_bytes())
}

/// Stationsposition (GPS, sonst Konfiguration) und aktuelle Flugzeuge.
fn data_json(s: &Status, fallback: Option<(f64, f64)>) -> String {
    let station = match (s.gps.lat, s.gps.lon, fallback) {
        (Some(lat), Some(lon), _) => {
            let alt = s
                .gps
                .alt_m
                .map(|a| format!(",\"alt_m\":{a:.0}"))
                .unwrap_or_default();
            format!("{{\"lat\":{lat:.6},\"lon\":{lon:.6},\"source\":\"gps\"{alt}}}")
        }
        (_, _, Some((lat, lon))) => {
            format!("{{\"lat\":{lat:.6},\"lon\":{lon:.6},\"source\":\"config\"}}")
        }
        _ => "null".into(),
    };
    let data = if s.aircraft_json.is_empty() {
        "null"
    } else {
        &s.aircraft_json
    };
    let ogn = if s.ogn_json.is_empty() {
        "[]"
    } else {
        &s.ogn_json
    };
    format!(
        "{{\"station\":{station},\"online\":{},\"data\":{data},\"ogn\":{ogn}}}",
        s.adsb_online
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_without_position() {
        let j = data_json(&Status::default(), None);
        assert_eq!(j, "{\"station\":null,\"online\":false,\"data\":null,\"ogn\":[]}");
    }

    #[test]
    fn gps_has_priority_over_config() {
        let mut s = Status::default();
        s.gps.lat = Some(48.5);
        s.gps.lon = Some(11.25);
        let j = data_json(&s, Some((1.0, 2.0)));
        assert!(j.contains("\"lat\":48.500000,\"lon\":11.250000,\"source\":\"gps\""));
    }
}
