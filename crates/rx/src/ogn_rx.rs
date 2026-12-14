//! Empfang auf dem zweiten Dongle: OGN und ADS-L dekodieren und Status/Karte versorgen.

use std::collections::HashMap;
use std::fmt::Write;
use std::time::{Duration, Instant};

use adsb::category;
use ogn::adsl;
use ogn::demod::{Demodulator, Protocol, CENTER_HZ, SAMPLE_RATE};
use ogn::ldpc::Ldpc;
use ogn::packet::{self, Report};
use sdr_core::rtlsdr::RtlSdrSource;
use sdr_core::{read_full, DongleConfig};
use status::{Beacon, Shared};

const TIMEOUT: Duration = Duration::from_secs(60);

/// Schlüssel: (Protokoll, Adresse)
type Aircraft = HashMap<(&'static str, u32), (Report, Instant)>;

fn load_code(path: &str) -> Result<Ldpc, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    Ldpc::from_source(&text).map_err(|e| format!("{path}: {e}"))
}

/// Startet den OGN-Empfang in einem eigenen Thread.
pub fn spawn(cfg: DongleConfig, shared: Shared) {
    let path = cfg.ldpc_table.clone().unwrap_or_else(|| "ldpc.cpp".into());
    let code = load_code(&path)
        .map_err(|e| log::warn!("OGN deaktiviert (ADS-L läuft), LDPC-Tabelle fehlt: {e}"))
        .ok();
    if cfg.sample_rate != SAMPLE_RATE || cfg.center_hz != CENTER_HZ {
        log::warn!("OGN/ADS-L deaktiviert: benötigt {CENTER_HZ} Hz und {SAMPLE_RATE} S/s");
        return;
    }
    std::thread::spawn(move || run(cfg, code, shared));
}

fn run(cfg: DongleConfig, code: Option<Ldpc>, shared: Shared) {
    {
        let mut s = shared.lock().unwrap();
        s.ogn_messages = code.is_some().then_some(0);
        s.adsl_messages = Some(0);
    }
    let mut demod = Demodulator::new(code);
    let mut buf = vec![0u8; 1 << 18];
    let mut frames = Vec::new();
    let mut aircraft: Aircraft = HashMap::new();

    loop {
        match RtlSdrSource::open(&cfg) {
            Ok(mut src) => {
                log::info!("OGN-Dongle '{}' geöffnet: {} Hz", cfg.serial, cfg.center_hz);
                loop {
                    let n = match read_full(&mut src, &mut buf) {
                        Ok(0) => break,
                        Ok(n) => n,
                        Err(e) => {
                            log::error!("OGN-Empfang abgebrochen: {e}");
                            break;
                        }
                    };
                    frames.clear();
                    demod.process(&buf[..n & !1], &mut frames);

                    for f in &frames {
                        let (name, report) = match f.protocol {
                            Protocol::Ogn => ("OGN", packet::decode(&f.data)),
                            Protocol::Adsl => ("ADS-L", adsl::decode(&f.data)),
                        };
                        let Some(r) = report else { continue };
                        log::info!(
                            "{name} {:06X} Kanal {} {} m",
                            r.address,
                            f.channel,
                            r.alt_m
                        );
                        let beacon = Beacon {
                            protocol: name,
                            id: r.address,
                            callsign: None,
                            kind: r.category.and_then(category::label),
                            alt_ft: Some((r.alt_m as f64 * 3.28084).round() as i32),
                            speed_kt: Some(r.speed_ms * 1.943844),
                            track_deg: Some(r.track_deg),
                            lat: Some(r.lat),
                            lon: Some(r.lon),
                            signal: f.signal,
                            received: Instant::now(),
                        };
                        aircraft.insert((name, r.address), (r, Instant::now()));
                        let mut s = shared.lock().unwrap();
                        match f.protocol {
                            Protocol::Ogn => s.ogn_messages = s.ogn_messages.map(|n| n + 1),
                            Protocol::Adsl => s.adsl_messages = s.adsl_messages.map(|n| n + 1),
                        }
                        s.beacon = Some(beacon);
                    }

                    aircraft.retain(|_, (_, seen)| seen.elapsed() <= TIMEOUT);
                    shared.lock().unwrap().ogn_json = to_json(&aircraft);
                }
            }
            Err(e) => log::error!("OGN-Dongle: {e}"),
        }
        shared.lock().unwrap().ogn_json.clear();
        std::thread::sleep(Duration::from_secs(5));
    }
}

/// JSON-Array im Stil von `aircraft.json` für die Karte.
fn to_json(aircraft: &Aircraft) -> String {
    let mut s = String::from("[");
    for (i, ((name, _), (r, seen))) in aircraft.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "{{\"hex\":\"{}-{:06x}\",\"source\":\"{name}\",\"lat\":{:.5},\"lon\":{:.5},\
             \"alt_baro\":{:.0},\"gs\":{:.1},\"track\":{:.1},\"seen\":{:.1}",
            name.to_lowercase().replace('-', ""),
            r.address,
            r.lat,
            r.lon,
            r.alt_m as f64 * 3.28084,
            r.speed_ms * 1.943844,
            r.track_deg,
            seen.elapsed().as_secs_f64()
        );
        if let Some(c) = r.category {
            let _ = write!(s, ",\"category\":\"{c}\"");
        }
        s.push('}');
    }
    s.push(']');
    s
}
