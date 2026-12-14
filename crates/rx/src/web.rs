//! Small web server: map page (`/`), live data (`/data.json`) and settings
//! (`/settings`), over HTTP or HTTPS. Settings can only be changed over HTTPS.

use crate::airspace;
use crate::settings::{SaveError, Settings, Source, Store, GAINS};

use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde::Deserialize;
use serde_json::json;
use status::{Shared, Status};
use std::io::{self, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const INDEX: &str = include_str!("web/index.html");

/// Largest accepted request body.
const MAX_BODY: usize = 4096;

/// A browser counts as connected for this long after its last request.
const VIEWER_TIMEOUT: Duration = Duration::from_secs(10);

/// Text on the map if HTTPS is wanted but there is no valid certificate.
const NO_CERTIFICATE: &str = "No valid TLS certificate";

/// Loaded certificate with its validity period (Unix seconds).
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

/// What a port serves.
#[derive(Clone)]
pub enum Mode {
    /// map over HTTP; `warn`: with the note about the missing certificate
    Http { warn: bool },
    Https(Arc<ServerConfig>),
    /// Redirects to the HTTPS port as long as the certificate is valid. After that
    /// (expired) the port serves the map itself again, with the warning.
    Redirect(u16, Arc<Certificate>),
}

/// Reads certificate and key (PEM). Fails if a file is missing or unreadable, or
/// if the two do not match. The validity period is checked by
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

/// Starts the server.
pub fn spawn(port: u16, mode: Mode, shared: Shared, store: Arc<Store>) -> io::Result<()> {
    let listener = TcpListener::bind(("0.0.0.0", port))?;
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let shared = shared.clone();
            let mode = mode.clone();
            let store = store.clone();
            thread::spawn(move || {
                if let Err(e) = serve(stream, &mode, &shared, &store) {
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
    store: &Store,
) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    let peer = stream.peer_addr().ok().map(|a| a.ip());
    match mode {
        Mode::Http { warn } => {
            let request = Connection { peer, secure: false, warn: *warn };
            handle(&mut stream, &request, None, shared, store)
        }
        Mode::Redirect(port, certificate) => {
            // Checked on every request, so that expiry during operation counts too.
            let valid = certificate.is_valid();
            let request = Connection { peer, secure: false, warn: !valid };
            handle(&mut stream, &request, valid.then_some(*port), shared, store)
        }
        Mode::Https(config) => {
            let conn = ServerConnection::new(config.clone()).map_err(io::Error::other)?;
            let mut tls = StreamOwned::new(conn, stream);
            let request = Connection { peer, secure: true, warn: false };
            handle(&mut tls, &request, None, shared, store)?;
            tls.conn.send_close_notify();
            tls.flush()
        }
    }
}

/// Redirect target built from the `Host` field of the request; `None` if the field
/// is missing or contains unexpected characters.
fn https_location(request: &str, path: &str, port: u16) -> Option<String> {
    let host = request.lines().skip(1).find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("host").then(|| value.trim())
    })?;
    // Cut off the port; with IPv6 the address is in square brackets.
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

/// What is known about the connection of a request.
struct Connection {
    peer: Option<IpAddr>,
    secure: bool,
    /// show the warning about the missing certificate
    warn: bool,
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().skip(1).find_map(|line| {
        let (n, value) = line.split_once(':')?;
        n.eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    password: String,
    settings: Settings,
}

/// The current settings and whether they can be changed on this connection.
fn settings_json(store: &Store, secure: bool) -> String {
    let reason = if !secure {
        Some("Open this page over HTTPS to change the settings.")
    } else if !store.has_password() {
        Some("No password is set. Run `airtraffic-rx set-password` on the Pi.")
    } else {
        None
    };
    json!({
        "settings": store.get(),
        "editable": reason.is_none(),
        "reason": reason,
        "gains": GAINS,
    })
    .to_string()
}

/// Answer to a change request: status line, JSON body and whether to restart.
fn change_settings(
    head: &str,
    body: &[u8],
    connection: &Connection,
    store: &Store,
    shared: &Shared,
) -> (&'static str, String, bool) {
    let error = |code, text: &str| (code, json!({ "error": text }).to_string(), false);
    if !connection.secure {
        return error("403 Forbidden", "settings can only be changed over HTTPS");
    }
    // A form on a foreign web page cannot send this content type.
    if !header(head, "content-type").is_some_and(|t| t.starts_with("application/json")) {
        return error("415 Unsupported Media Type", "expected JSON");
    }
    let Ok(change) = serde_json::from_slice::<Change>(body) else {
        return error("400 Bad Request", "incomplete or unreadable settings");
    };
    match store.save(&change.password, change.settings) {
        Ok(restart) => {
            store.get().show_on(&mut shared.lock().unwrap());
            log::info!("settings changed in the web interface");
            // Under systemd (Restart=always) the program comes back by itself.
            let automatic = std::env::var_os("INVOCATION_ID").is_some();
            let state = match (restart, automatic) {
                (false, _) => "none",
                (true, true) => "now",
                (true, false) => "manual",
            };
            (
                "200 OK",
                json!({ "restart": state }).to_string(),
                restart && automatic,
            )
        }
        Err(SaveError::WrongPassword) => error("403 Forbidden", "wrong password"),
        Err(SaveError::TooManyAttempts) => error(
            "429 Too Many Requests",
            "too many wrong passwords, wait a minute",
        ),
        Err(SaveError::NoPassword) => error("409 Conflict", "no password is set on the Pi"),
        Err(SaveError::Invalid(what)) => error("400 Bad Request", &what),
        Err(SaveError::Io(what)) => error("500 Internal Server Error", &what),
    }
}

fn handle<S: Read + Write>(
    stream: &mut S,
    connection: &Connection,
    redirect: Option<u16>,
    shared: &Shared,
    store: &Store,
) -> io::Result<()> {
    // Request head (8 KiB at most), then a body of at most `MAX_BODY` bytes.
    let mut request = Vec::new();
    let mut chunk = [0u8; 1024];
    let end_of_head = |r: &[u8]| r.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4);
    while end_of_head(&request).is_none() && request.len() < 8192 {
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        request.extend_from_slice(&chunk[..n]);
    }
    let start = end_of_head(&request).unwrap_or(request.len());
    let mut body = request.split_off(start);
    let text = String::from_utf8_lossy(&request);
    let length = header(&text, "content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    if length <= MAX_BODY {
        while body.len() < length {
            let n = stream.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
        }
    }
    let mut parts = text.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));

    if let Some(port) = redirect {
        let head = match https_location(&text, path, port) {
            // Temporary only: a browser remembers a permanent redirect even if the
            // certificate is missing or has expired later on.
            Some(url) => format!("307 Temporary Redirect\r\nLocation: {url}\r\nCache-Control: no-store"),
            None => "400 Bad Request".into(),
        };
        return write!(
            stream,
            "HTTP/1.1 {head}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
    }

    let route = path.split('?').next().unwrap_or("");
    let mut restart = false;
    let (code, mime, body) = if method == "POST" && route == "/settings" {
        let (code, answer, again) = if length > MAX_BODY {
            ("413 Payload Too Large", String::new(), false)
        } else {
            change_settings(&text, &body, connection, store, shared)
        };
        restart = again;
        (code, "application/json", answer)
    } else if method != "GET" {
        ("405 Method Not Allowed", "text/plain", String::new())
    } else {
        match route {
            "/" | "/index.html" => ("200 OK", "text/html; charset=utf-8", INDEX.to_string()),
            "/data.json" => {
                let status = {
                    let mut s = shared.lock().unwrap();
                    let now = Instant::now();
                    // Only the data request counts: it runs as long as the page is open.
                    if let Some(ip) = connection.peer {
                        s.web_viewers.insert(ip, now);
                    }
                    s.web_viewers
                        .retain(|_, seen| now.duration_since(*seen) < VIEWER_TIMEOUT);
                    s.clone()
                };
                let body = data_json(&status, &store.get(), connection.warn);
                ("200 OK", "application/json", body)
            }
            "/airspace.json" => (
                "200 OK",
                "application/json",
                json!({ "airspaces": airspace::load(store.directory()) }).to_string(),
            ),
            "/settings" => (
                "200 OK",
                "application/json",
                settings_json(store, connection.secure),
            ),
            _ => ("404 Not Found", "text/plain", String::new()),
        }
    };
    write!(
        stream,
        "HTTP/1.1 {code}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body.as_bytes())?;
    if restart {
        stream.flush()?;
        thread::spawn(|| {
            thread::sleep(Duration::from_secs(1));
            log::info!("restarting to apply the new settings");
            std::process::exit(0);
        });
    }
    Ok(())
}

/// The same information as on the display, for the status column of the web page.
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

/// Position of the station as JSON: GPS or the fixed position, as configured.
fn station_json(s: &Status, settings: &Settings) -> serde_json::Value {
    let p = &settings.position;
    let gps = s.gps.lat.zip(s.gps.lon).filter(|_| p.source == Source::Gps);
    let (position, source, alt_m) = match (gps, p.coordinates()) {
        (Some(position), _) => (position, "gps", s.gps.alt_m),
        (None, Some(position)) => {
            let source = if p.source == Source::Fixed { "fixed" } else { "config" };
            (position, source, p.alt_m)
        }
        _ => return serde_json::Value::Null,
    };
    let round = |v: f64| (v * 1e6).round() / 1e6;
    json!({
        "lat": round(position.0),
        "lon": round(position.1),
        "source": source,
        "alt_m": alt_m.map(f64::round),
    })
}

/// Station position, current aircraft, status and the limits of the proximity warning.
fn data_json(s: &Status, settings: &Settings, warn: bool) -> String {
    let station = station_json(s, settings);
    let w = &settings.warning;
    let proximity = w
        .enabled
        .then(|| json!({ "radius_km": w.radius_km, "height_m": w.height_m, "ignore": w.ignore }));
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
        "{{\"station\":{station},\"online\":{},\"data\":{data},\"ogn\":{ogn},\"status\":{},\"warning\":{},\"proximity\":{},\"units\":{},\"airspaces\":{}}}",
        s.adsb_online,
        status_json(s, Instant::now()),
        json!(warn.then_some(NO_CERTIFICATE)),
        json!(proximity),
        json!(settings.units),
        settings.airspaces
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

    /// Certificate with the given range of validity years, as files.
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
        // missing file, and a pair that does not belong together
        let (cert, _) = certificate("a", 2000, 2999);
        let (_, other_key) = certificate("b", 2000, 2999);
        assert!(load_tls(&cert, "gibt-es-nicht.pem").is_err());
        assert!(load_tls(&cert, &other_key).is_err());
    }

    fn settings(position: Option<(f64, f64)>) -> Settings {
        let mut s = Settings::from_config(&crate::settings::tests::config());
        s.position.lat = position.map(|p| p.0);
        s.position.lon = position.map(|p| p.1);
        s
    }

    /// Request from a byte buffer; collects the answer.
    struct Exchange {
        request: io::Cursor<Vec<u8>>,
        answer: Vec<u8>,
    }

    impl Read for Exchange {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.request.read(buf)
        }
    }

    impl Write for Exchange {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.answer.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn settings_are_changed_over_https_with_password_only() {
        let dir = crate::settings::tests::directory("web");
        crate::settings::set_password(&dir, "secret-pass").unwrap();
        let store = Store::open(&dir, settings(None));
        let shared = Shared::default();
        let post = |secure: bool, mime: &str, password: &str| {
            let mut new = store.get();
            new.warning.radius_km = 7.0;
            let body = json!({ "password": password, "settings": new }).to_string();
            let request = format!(
                "POST /settings HTTP/1.1\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let mut x = Exchange {
                request: io::Cursor::new(request.into_bytes()),
                answer: Vec::new(),
            };
            let connection = Connection { peer: None, secure, warn: false };
            handle(&mut x, &connection, None, &shared, &store).unwrap();
            String::from_utf8(x.answer).unwrap()
        };
        let json_type = "application/json";
        assert!(post(false, json_type, "secret-pass").starts_with("HTTP/1.1 403"));
        assert!(post(true, "text/plain", "secret-pass").starts_with("HTTP/1.1 415"));
        assert!(post(true, json_type, "wrong").starts_with("HTTP/1.1 403"));
        assert_eq!(store.get().warning.radius_km, 5.0);
        assert!(post(true, json_type, "secret-pass").starts_with("HTTP/1.1 200"));
        assert_eq!(store.get().warning.radius_km, 7.0);
    }

    #[test]
    fn fixed_position_replaces_gps() {
        let mut s = Status::default();
        s.gps.lat = Some(48.5);
        s.gps.lon = Some(11.25);
        let mut fixed = settings(Some((1.0, 2.0)));
        fixed.position.source = Source::Fixed;
        fixed.position.alt_m = Some(120.0);
        let station = station_json(&s, &fixed);
        assert_eq!(
            station,
            json!({ "lat": 1.0, "lon": 2.0, "source": "fixed", "alt_m": 120.0 })
        );
        fixed.position.source = Source::Gps;
        assert_eq!(station_json(&s, &fixed)["source"], "gps");
        assert_eq!(station_json(&Status::default(), &fixed)["source"], "config");
    }

    #[test]
    fn warning_only_without_certificate() {
        let warning = |warn| {
            let text = data_json(&Status::default(), &settings(None), warn);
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
        let j = data_json(&Status::default(), &settings(None), false);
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
        let text = data_json(&s, &settings(None), false);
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
        let j = data_json(&s, &settings(Some((1.0, 2.0))), false);
        let station = serde_json::from_str::<serde_json::Value>(&j).unwrap()["station"].clone();
        assert_eq!((&station["lat"], &station["lon"]), (&json!(48.5), &json!(11.25)));
        assert_eq!(station["source"], "gps");
    }
}
