mod net;
#[cfg(feature = "rtlsdr")]
mod ogn_rx;
#[cfg_attr(not(feature = "rtlsdr"), allow(dead_code))]
mod web;

use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use adsb::{beast, category, decode::decode, demod::Demodulator, json, sbs, track::TrackManager};
use anyhow::{anyhow, Result};
use clap::{Parser, Subcommand};
use net::Broadcaster;
use sdr_core::{read_full, Config, FileSource, IqSource};
use status::{Beacon, Shared};

#[derive(Parser)]
#[command(name = "airtraffic-rx", about = "ADS-B / OGN / ADS-L receiver")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Decode ADS-B from a file recorded with `rtl_sdr -f 1090000000 -s 2000000`
    DecodeFile {
        path: PathBuf,
        #[arg(long, default_value_t = 2_000_000)]
        sample_rate: u32,
    },
    /// Check a configuration file
    CheckConfig { path: PathBuf },
    /// Live reception from the dongles (build with `--features rtlsdr`)
    Run {
        #[arg(short, long, default_value = "config.toml")]
        config: PathBuf,
    },
}

/// Ausgabekanäle für dekodierte Nachrichten.
struct Outputs {
    beast: Option<Broadcaster>,
    sbs: Option<Broadcaster>,
    json_dir: Option<PathBuf>,
    print: bool,
}

fn main() -> Result<()> {
    env_logger::init();
    match Cli::parse().cmd {
        Cmd::DecodeFile { path, sample_rate } => {
            let mut src = FileSource::open(path)?;
            let out = Outputs {
                beast: None,
                sbs: None,
                json_dir: None,
                print: true,
            };
            process_stream(&mut src, sample_rate, &out, None)
        }
        Cmd::Run { config } => run(config),
        Cmd::CheckConfig { path } => {
            let cfg = Config::load(&path).map_err(|e| anyhow!("{e}"))?;
            println!("{cfg:#?}");
            Ok(())
        }
    }
}

#[cfg(not(feature = "rtlsdr"))]
fn run(_config: PathBuf) -> Result<()> {
    Err(anyhow!(
        "Ohne Hardware-Unterstützung gebaut: `cargo build --release --features rtlsdr`"
    ))
}

#[cfg(feature = "rtlsdr")]
fn run(config: PathBuf) -> Result<()> {
    use sdr_core::rtlsdr::RtlSdrSource;

    let cfg = Config::load(&config).map_err(|e| anyhow!("{e}"))?;
    let adsb_cfg = cfg
        .adsb
        .ok_or_else(|| anyhow!("Abschnitt [adsb] fehlt in {}", config.display()))?;

    let o = &cfg.output;
    let listen = |port: u16, name: &str| -> Result<Option<Broadcaster>> {
        if port == 0 {
            return Ok(None);
        }
        let b = Broadcaster::listen(port)
            .map_err(|e| anyhow!("{name}-Port {port} nicht verfügbar: {e}"))?;
        log::info!("{name}-Server auf Port {port}");
        Ok(Some(b))
    };
    let out = Outputs {
        beast: listen(o.beast_port, "Beast")?,
        sbs: listen(o.sbs_port, "SBS")?,
        json_dir: o.json_dir.as_ref().map(PathBuf::from),
        print: o.print,
    };

    let shared = Shared::default();
    start_web(&cfg.web, &shared)?;
    let services = [("SBS", o.sbs_port), ("Beast", o.beast_port)];
    let services = services.into_iter().filter(|s| s.1 != 0).collect();
    status::net::spawn(shared.clone(), services);
    if cfg.status.gps {
        status::gps::spawn(shared.clone(), cfg.status.gpsd.clone());
    }
    if cfg.status.display {
        status::fb::spawn(shared.clone(), cfg.status.framebuffer.clone());
    }

    if let Some(ogn_cfg) = cfg.ogn.clone() {
        ogn_rx::spawn(ogn_cfg, shared.clone());
    }

    // Fällt der Dongle aus, läuft die Anzeige weiter und wir verbinden neu.
    loop {
        match RtlSdrSource::open(&adsb_cfg) {
            Ok(mut src) => {
                log::info!(
                    "ADS-B-Dongle '{}' geöffnet: {} Hz, {} S/s",
                    adsb_cfg.serial,
                    adsb_cfg.center_hz,
                    adsb_cfg.sample_rate
                );
                shared.lock().unwrap().adsb_online = true;
                if let Err(e) =
                    process_stream(&mut src, adsb_cfg.sample_rate, &out, Some(&shared))
                {
                    log::error!("ADS-B-Empfang abgebrochen: {e}");
                }
            }
            Err(e) => log::error!("ADS-B-Dongle: {e}"),
        }
        {
            let mut s = shared.lock().unwrap();
            s.adsb_online = false;
            s.aircraft_json.clear();
            s.adsb_aircraft = 0;
        }
        std::thread::sleep(std::time::Duration::from_secs(5));
    }
}

/// Mit Zertifikat läuft die Karte per HTTPS, und `port` leitet dorthin weiter,
/// solange das Zertifikat gültig ist. Sonst liefert `port` die Karte per HTTP mit
/// einem Warnhinweis.
#[cfg(feature = "rtlsdr")]
fn start_web(cfg: &sdr_core::WebConfig, shared: &Shared) -> Result<()> {
    let fallback = cfg.station_lat.zip(cfg.station_lon);
    let start = |port: u16, mode: web::Mode| {
        web::spawn(port, mode, shared.clone(), fallback)
            .map_err(|e| anyhow!("Web-Port {port} nicht verfügbar: {e}"))
    };
    let certificate = if cfg.https_port != 0 {
        web::load_tls(&cfg.tls_cert, &cfg.tls_key)
            .map_err(|e| log::warn!("Kein Zertifikat, Karte per HTTP mit Warnhinweis: {e}"))
            .ok()
    } else {
        None
    };
    if let Some(certificate) = certificate {
        start(cfg.https_port, web::Mode::Https(certificate.server.clone()))?;
        log::info!("Karte auf https://0.0.0.0:{}/", cfg.https_port);
        if !certificate.is_valid() {
            log::warn!(
                "Zertifikat {} ist abgelaufen oder noch nicht gültig: keine Weiterleitung",
                cfg.tls_cert
            );
        }
        if cfg.port != 0 {
            let certificate = std::sync::Arc::new(certificate);
            start(cfg.port, web::Mode::Redirect(cfg.https_port, certificate))?;
        }
    } else if cfg.port != 0 {
        // Ohne Warnung nur, wenn HTTPS bewusst abgeschaltet ist.
        let warn = cfg.https_port != 0;
        start(cfg.port, web::Mode::Http { warn })?;
        log::info!("Karte auf http://0.0.0.0:{}/", cfg.port);
    }
    Ok(())
}

/// Liest IQ-Daten bis zum Ende (Datei) bzw. unbegrenzt (Dongle), dekodiert,
/// führt Tracks und bedient die Ausgabekanäle.
fn process_stream(
    src: &mut dyn IqSource,
    sample_rate: u32,
    out: &Outputs,
    shared: Option<&Shared>,
) -> Result<()> {
    const TRACK_TIMEOUT_S: f64 = 60.0;

    let sr = sample_rate as f64;
    let mut demod = Demodulator::new();
    let mut tracks = TrackManager::new();
    let mut buf = vec![0u8; 1 << 18]; // Vielfaches von 512 und gerade (IQ-Paare)
    let mut frames = Vec::new();
    let mut count = 0u64;
    let mut bytes_total = 0u64;
    let mut last_housekeeping = 0.0f64;

    loop {
        let n = read_full(src, &mut buf)?;
        if n == 0 {
            break;
        }
        bytes_total += (n & !1) as u64;
        frames.clear();
        demod.known = tracks.iter().map(|t| t.icao).collect();
        demod.process(&buf[..n & !1], &mut frames);

        for f in &frames {
            let Some(msg) = decode(&f.data) else { continue };
            count += 1;
            let now = f.sample_pos as f64 / sr;

            if let Some(b) = &out.beast {
                // 12-MHz-Zeitstempel aus der Sample-Position
                let ts = (f.sample_pos as f64 * 12_000_000.0 / sr) as u64;
                b.send(&beast::encode(&f.data, ts, f.signal));
            }
            tracks.update(&msg, now);
            tracks.set_signal(msg.icao, f.signal);
            let Some(track) = tracks.get(msg.icao) else { continue };
            if let Some(b) = &out.sbs {
                if let Some(line) = sbs::format(&msg, track) {
                    b.send(line.as_bytes());
                }
            }
            if let Some(shared) = shared {
                let beacon = Beacon {
                    protocol: "ADS-B",
                    id: track.icao,
                    callsign: track.callsign.clone(),
                    kind: track.category.as_deref().and_then(category::label),
                    alt_ft: track.altitude_ft,
                    speed_kt: track.speed_kt,
                    track_deg: track.track_deg,
                    lat: track.lat,
                    lon: track.lon,
                    signal: f.signal,
                    received: Instant::now(),
                };
                let mut s = shared.lock().unwrap();
                s.adsb_messages += 1;
                s.beacon = Some(beacon);
            }
            if out.print {
                println!("{:>12}  {msg}", f.sample_pos);
            }
        }

        // Nach den Frames: auch gerade erst bekannt gewordene Flugzeuge zählen.
        for identity in demod.identities.drain(..) {
            if tracks.hear_squawk(identity.icao, identity.squawk) {
                let line = tracks.get(identity.icao).and_then(sbs::squawk_line);
                if let (Some(b), Some(line)) = (&out.sbs, line) {
                    b.send(line.as_bytes());
                }
            }
        }

        let stream_now = (bytes_total / 2) as f64 / sr;
        if stream_now - last_housekeeping >= 1.0 {
            last_housekeeping = stream_now;
            tracks.expire(stream_now, TRACK_TIMEOUT_S);
            if let Some(shared) = shared {
                let list = json::aircraft_json(&tracks, unix_time(), stream_now, count);
                let mut s = shared.lock().unwrap();
                s.adsb_aircraft = tracks.len();
                s.aircraft_json = list;
            }
            if let Some(dir) = &out.json_dir {
                if let Err(e) = write_json(dir, &tracks, stream_now, count) {
                    log::warn!("aircraft.json konnte nicht geschrieben werden: {e}");
                }
            }
        }
    }
    eprintln!("{count} Nachrichten dekodiert, {} Flugzeuge", tracks.len());
    Ok(())
}

fn unix_time() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn write_json(
    dir: &std::path::Path,
    tracks: &TrackManager,
    stream_now: f64,
    total: u64,
) -> std::io::Result<()> {
    let text = json::aircraft_json(tracks, unix_time(), stream_now, total);
    let tmp = dir.join("aircraft.json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, dir.join("aircraft.json"))
}
