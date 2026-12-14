//! Kleiner HTTP-Server: Kartenseite (`/`) und Live-Daten (`/data.json`).

use serde_json::json;
use status::{Shared, Status};
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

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

/// Dieselben Angaben wie auf dem Display, für die Statusspalte der Webseite.
fn status_json(s: &Status, now: Instant) -> serde_json::Value {
    let g = &s.gps;
    let beacon = s.beacon.as_ref().map(|b| {
        json!({
            "protocol": b.protocol,
            "id": format!("{:06X}", b.id),
            "callsign": b.callsign,
            "kind": b.kind,
            "age_s": now.saturating_duration_since(b.received).as_secs(),
            "signal": b.signal,
            "alt_ft": b.alt_ft,
            "speed_kt": b.speed_kt,
            "track_deg": b.track_deg,
            "lat": b.lat,
            "lon": b.lon,
        })
    });
    json!({
        "gps": {
            "connected": g.connected,
            "quality": g.quality,
            "mode": g.mode,
            "used": g.satellites_used,
            "view": g.satellites_view,
            "lat": g.lat,
            "lon": g.lon,
            "alt_m": g.alt_m,
        },
        "adsb": {
            "online": s.adsb_online,
            "messages": s.adsb_messages,
            "aircraft": s.adsb_aircraft,
        },
        "ogn_messages": s.ogn_messages,
        "adsl_messages": s.adsl_messages,
        "beacon": beacon,
        "net": {
            "lan": s.lan_up,
            "wlan": s.wlan_up,
            "host": s.hostname,
            "ipv4": s.ipv4,
            "ipv6": s.ipv6,
            "internet": s.internet,
        },
    })
}

/// Stationsposition (GPS, sonst Konfiguration), aktuelle Flugzeuge und Status.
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
        "{{\"station\":{station},\"online\":{},\"data\":{data},\"ogn\":{ogn},\"status\":{}}}",
        s.adsb_online,
        status_json(s, Instant::now())
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_without_position() {
        let j = data_json(&Status::default(), None);
        assert!(j.starts_with(
            "{\"station\":null,\"online\":false,\"data\":null,\"ogn\":[],\"status\":{"
        ));
    }

    #[test]
    fn status_matches_display_content() {
        let now = Instant::now();
        let s = Status {
            lan_up: true,
            ogn_messages: Some(3),
            hostname: Some("a\"b".into()),
            beacon: Some(status::Beacon {
                protocol: "OGN",
                id: 0xABC,
                callsign: None,
                kind: Some("Segelflugzeug"),
                alt_ft: Some(3000),
                speed_kt: None,
                track_deg: None,
                lat: None,
                lon: None,
                signal: 40,
                received: now,
            }),
            ..Status::default()
        };
        let text = data_json(&s, None);
        let j: serde_json::Value = serde_json::from_str(&text).unwrap();
        let status = &j["status"];
        assert_eq!(status["beacon"]["id"], "000ABC");
        assert_eq!(status["ogn_messages"], 3);
        assert!(status["adsl_messages"].is_null());
        assert_eq!(status["net"]["lan"], true);
        assert_eq!(status["net"]["host"], "a\"b");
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
