//! Kleiner Webserver: Kartenseite (`/`) und Live-Daten (`/data.json`), per HTTP
//! oder HTTPS.

use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::json;
use status::{Shared, Status};
use std::io::{self, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const INDEX: &str = include_str!("web/index.html");

/// So lange nach der letzten Abfrage zählt ein Browser als verbunden.
const VIEWER_TIMEOUT: Duration = Duration::from_secs(10);

/// Text auf der Karte, wenn HTTPS gewünscht, aber kein gültiges Zertifikat da ist.
const NO_CERTIFICATE: &str = "No valid TLS certificate";

/// Geladenes Zertifikat samt Gültigkeitszeitraum (Unix-Sekunden).
pub struct Certificate {
    pub server: Arc<ServerConfig>,
    not_before: i64,
    not_after: i64,
}

impl Certificate {
    pub fn is_valid_at(&self, now: i64) -> bool {
        (self.not_before..=self.not_after).contains(&now)
    }

    pub fn is_valid(&self) -> bool {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        self.is_valid_at(now)
    }
}

/// Was ein Port ausliefert.
#[derive(Clone)]
pub enum Mode {
    /// Karte per HTTP; `warn`: mit Hinweis auf das fehlende Zertifikat
    Http { warn: bool },
    Https(Arc<ServerConfig>),
    /// Verweist auf den HTTPS-Port, solange das Zertifikat gültig ist. Danach
    /// (abgelaufen) liefert der Port wieder selbst die Karte, mit Warnhinweis.
    Redirect(u16, Arc<Certificate>),
}

/// Liest Zertifikat und Schlüssel (PEM). Fehler, wenn eine Datei fehlt, unlesbar
/// ist oder beide nicht zusammenpassen. Die Gültigkeitsdauer prüft
/// [`Certificate::is_valid`].
pub fn load_tls(cert: &str, key: &str) -> Result<Certificate, String> {
    let certs = CertificateDer::pem_file_iter(cert)
        .and_then(|i| i.collect::<Result<Vec<_>, _>>())
        .map_err(|e| format!("{cert}: {e}"))?;
    let leaf = certs.first().ok_or_else(|| format!("{cert}: no certificate found"))?;
    let (not_before, not_after) = {
        let (_, parsed) = x509_parser::parse_x509_certificate(leaf.as_ref())
            .map_err(|e| format!("{cert}: {e}"))?;
        let validity = parsed.validity();
        (
            validity.not_before.timestamp(),
            validity.not_after.timestamp(),
        )
    };
    let key = PrivateKeyDer::from_pem_file(key).map_err(|e| format!("{key}: {e}"))?;
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let server = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .and_then(|b| b.with_no_client_auth().with_single_cert(certs, key))
        .map_err(|e| e.to_string())?;
    Ok(Certificate {
        server: Arc::new(server),
        not_before,
        not_after,
    })
}

/// Startet den Server. `fallback` ist die Stationsposition ohne GPS-Fix.
pub fn spawn(
    port: u16,
    mode: Mode,
    shared: Shared,
    fallback: Option<(f64, f64)>,
) -> io::Result<()> {
    let listener = TcpListener::bind(("0.0.0.0", port))?;
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let shared = shared.clone();
            let mode = mode.clone();
            thread::spawn(move || {
                if let Err(e) = serve(stream, &mode, &shared, fallback) {
                    log::debug!("HTTP: {e}");
                }
            });
        }
    });
    Ok(())
}

fn serve(
    mut stream: TcpStream,
    mode: &Mode,
    shared: &Shared,
    fallback: Option<(f64, f64)>,
) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    let peer = stream.peer_addr().ok().map(|a| a.ip());
    match mode {
        Mode::Http { warn } => handle(&mut stream, peer, None, *warn, shared, fallback),
        Mode::Redirect(port, certificate) => {
            // Bei jeder Anfrage geprüft, damit auch ein Ablauf im Betrieb zählt.
            let valid = certificate.is_valid();
            handle(
                &mut stream,
                peer,
                valid.then_some(*port),
                !valid,
                shared,
                fallback,
            )
        }
        Mode::Https(config) => {
            let conn = ServerConnection::new(config.clone()).map_err(io::Error::other)?;
            let mut tls = StreamOwned::new(conn, stream);
            handle(&mut tls, peer, None, false, shared, fallback)?;
            tls.conn.send_close_notify();
            tls.flush()
        }
    }
}

/// Ziel der Weiterleitung aus dem `Host`-Feld der Anfrage; `None`, wenn es fehlt
/// oder unerwartete Zeichen enthält.
fn https_location(request: &str, path: &str, port: u16) -> Option<String> {
    let host = request.lines().skip(1).find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("host").then(|| value.trim())
    })?;
    // Portangabe abschneiden; bei IPv6 steht die Adresse in eckigen Klammern.
    let host = match host.rfind(':') {
        Some(i) if !host[i..].contains(']') => &host[..i],
        _ => host,
    };
    let valid = !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-:[]".contains(c));
    (valid && path.starts_with('/')).then(|| format!("https://{host}:{port}{path}"))
}

fn handle<S: Read + Write>(
    stream: &mut S,
    peer: Option<IpAddr>,
    redirect: Option<u16>,
    warn: bool,
    shared: &Shared,
    fallback: Option<(f64, f64)>,
) -> io::Result<()> {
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

    if let Some(port) = redirect {
        let head = match https_location(&text, path, port) {
            // Nur vorübergehend: eine dauerhafte Weiterleitung merkt sich der Browser,
            // auch wenn das Zertifikat später fehlt oder abgelaufen ist.
            Some(url) => format!("307 Temporary Redirect\r\nLocation: {url}\r\nCache-Control: no-store"),
            None => "400 Bad Request".into(),
        };
        return write!(
            stream,
            "HTTP/1.1 {head}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
    }

    let (code, mime, body) = if method != "GET" {
        ("405 Method Not Allowed", "text/plain", String::new())
    } else {
        match path.split('?').next().unwrap_or("") {
            "/" | "/index.html" => ("200 OK", "text/html; charset=utf-8", INDEX.to_string()),
            "/data.json" => {
                let status = {
                    let mut s = shared.lock().unwrap();
                    let now = Instant::now();
                    // Nur die Datenabfrage zählt: sie läuft, solange die Seite offen ist.
                    if let Some(ip) = peer {
                        s.web_viewers.insert(ip, now);
                    }
                    s.web_viewers
                        .retain(|_, seen| now.duration_since(*seen) < VIEWER_TIMEOUT);
                    s.clone()
                };
                ("200 OK", "application/json", data_json(&status, fallback, warn))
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
    let mut viewers: Vec<IpAddr> = s
        .web_viewers
        .iter()
        .filter(|(_, seen)| now.saturating_duration_since(**seen) < VIEWER_TIMEOUT)
        .map(|(ip, _)| *ip)
        .collect();
    viewers.sort();
    let clients: Vec<_> = s
        .clients
        .iter()
        .map(|c| json!({ "service": c.service, "address": c.address.to_string() }))
        .chain(
            viewers
                .iter()
                .map(|ip| json!({ "service": "Web", "address": ip.to_string() })),
        )
        .collect();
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
            "clients": clients,
        },
    })
}

/// Stationsposition (GPS, sonst Konfiguration), aktuelle Flugzeuge und Status.
fn data_json(s: &Status, fallback: Option<(f64, f64)>, warn: bool) -> String {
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
        "{{\"station\":{station},\"online\":{},\"data\":{data},\"ogn\":{ogn},\"status\":{},\"warning\":{}}}",
        s.adsb_online,
        status_json(s, Instant::now()),
        json!(warn.then_some(NO_CERTIFICATE))
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redirects_to_https_on_the_same_host() {
        let to = |host: &str| https_location(&format!("GET / HTTP/1.1\r\nHost: {host}\r\n\r\n"), "/x", 8443);
        assert_eq!(to("pi.local:8080").as_deref(), Some("https://pi.local:8443/x"));
        assert_eq!(to("192.168.1.5").as_deref(), Some("https://192.168.1.5:8443/x"));
        assert_eq!(to("[fe80::1]:8080").as_deref(), Some("https://[fe80::1]:8443/x"));
        assert_eq!(to("evil.example/path"), None);
        assert_eq!(https_location("GET / HTTP/1.1\r\n\r\n", "/", 8443), None);
    }

    /// Zertifikat mit dem angegebenen Gültigkeitsjahr-Bereich als Dateien.
    fn certificate(name: &str, from: i32, to: i32) -> (String, String) {
        let dir = std::env::temp_dir().join(format!("airtraffic-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let key = rcgen::KeyPair::generate().unwrap();
        let mut params = rcgen::CertificateParams::new(vec!["pi".to_string()]).unwrap();
        params.not_before = rcgen::date_time_ymd(from, 1, 1);
        params.not_after = rcgen::date_time_ymd(to, 1, 1);
        let cert = params.self_signed(&key).unwrap();
        let path = |file: &str| dir.join(file).to_string_lossy().into_owned();
        std::fs::write(path("cert.pem"), cert.pem()).unwrap();
        std::fs::write(path("key.pem"), key.serialize_pem()).unwrap();
        (path("cert.pem"), path("key.pem"))
    }

    #[test]
    fn certificate_validity() {
        let load = |(c, k): (String, String)| load_tls(&c, &k);
        assert!(load(certificate("good", 2000, 2999)).unwrap().is_valid());
        assert!(!load(certificate("expired", 2000, 2001)).unwrap().is_valid());
        assert!(!load(certificate("future", 2998, 2999)).unwrap().is_valid());
        // Fehlende Datei und nicht zusammengehöriges Paar
        let (cert, _) = certificate("a", 2000, 2999);
        let (_, other_key) = certificate("b", 2000, 2999);
        assert!(load_tls(&cert, "gibt-es-nicht.pem").is_err());
        assert!(load_tls(&cert, &other_key).is_err());
    }

    #[test]
    fn warning_only_without_certificate() {
        let warning = |warn| {
            let text = data_json(&Status::default(), None, warn);
            serde_json::from_str::<serde_json::Value>(&text).unwrap()["warning"].clone()
        };
        assert_eq!(warning(true), NO_CERTIFICATE);
        assert!(warning(false).is_null());
    }

    #[test]
    fn lists_data_clients_and_recent_browsers() {
        let mut s = Status::default();
        s.clients.push(status::Client {
            service: "SBS",
            address: "192.168.1.9:50000".parse().unwrap(),
        });
        s.web_viewers
            .insert("192.168.1.5".parse().unwrap(), Instant::now());
        let clients = status_json(&s, Instant::now())["net"]["clients"].clone();
        assert_eq!(
            clients,
            json!([
                { "service": "SBS", "address": "192.168.1.9:50000" },
                { "service": "Web", "address": "192.168.1.5" }
            ])
        );
        let later = status_json(&s, Instant::now() + VIEWER_TIMEOUT);
        assert_eq!(later["net"]["clients"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn data_without_position() {
        let j = data_json(&Status::default(), None, false);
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
                kind: Some("Glider"),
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
        let text = data_json(&s, None, false);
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
        let j = data_json(&s, Some((1.0, 2.0)), false);
        assert!(j.contains("\"lat\":48.500000,\"lon\":11.250000,\"source\":\"gps\""));
    }
}
