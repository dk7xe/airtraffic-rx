//! Empfang auf dem zweiten Dongle: OGN dekodieren und Status/Karte versorgen.

use std::collections::HashMap;
use std::fmt::Write;
use std::time::{Duration, Instant};

use adsb::category;
use ogn::demod::{Demodulator, CENTER_HZ, SAMPLE_RATE};
use ogn::ldpc::Ldpc;
use ogn::packet::{decode, Report};
use sdr_core::rtlsdr::RtlSdrSource;
use sdr_core::{read_full, DongleConfig};
use status::{Beacon, Shared};

const TIMEOUT: Duration = Duration::from_secs(60);

fn load_code(path: &str) -> Result<Ldpc, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    Ldpc::from_source(&text).map_err(|e| format!("{path}: {e}"))
}

/// Startet den OGN-Empfang in einem eigenen Thread.
pub fn spawn(cfg: DongleConfig, shared: Shared) {
    let path = cfg.ldpc_table.clone().unwrap_or_else(|| "ldpc.cpp".into());
    let code = match load_code(&path) {
        Ok(code) => code,
        Err(e) => {
            log::warn!("OGN deaktiviert, LDPC-Tabelle fehlt: {e}");
            return;
        }
    };
    if cfg.sample_rate != SAMPLE_RATE || cfg.center_hz != CENTER_HZ {
        log::warn!("OGN deaktiviert: benötigt {CENTER_HZ} Hz und {SAMPLE_RATE} S/s");
        return;
    }
    std::thread::spawn(move || run(cfg, code, shared));
}

fn run(cfg: DongleConfig, code: Ldpc, shared: Shared) {
    let mut demod = Demodulator::new(code);
    let mut buf = vec![0u8; 1 << 18];
    let mut frames = Vec::new();
    let mut aircraft: HashMap<u32, (Report, Instant)> = HashMap::new();
    shared.lock().unwrap().ogn_messages = Some(0);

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
                        let Some(r) = decode(&f.data) else { continue };
                        log::info!(
                            "OGN {:06X} Kanal {} {} m",
                            r.address,
                            f.channel,
                            r.alt_m
                        );
                        let beacon = Beacon {
                            protocol: "OGN",
                            id: r.address,
                            callsign: None,
                            kind: r.category().and_then(category::label),
                            alt_ft: Some((r.alt_m as f64 * 3.28084).round() as i32),
                            speed_kt: Some(r.speed_ms * 1.943844),
                            track_deg: Some(r.track_deg),
                            lat: Some(r.lat),
                            lon: Some(r.lon),
                            signal: f.signal,
                            received: Instant::now(),
                        };
                        aircraft.insert(r.address, (r, Instant::now()));
                        let mut s = shared.lock().unwrap();
                        s.ogn_messages = s.ogn_messages.map(|n| n + 1);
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
fn to_json(aircraft: &HashMap<u32, (Report, Instant)>) -> String {
    let mut s = String::from("[");
    for (i, (r, seen)) in aircraft.values().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "{{\"hex\":\"ogn-{:06x}\",\"source\":\"OGN\",\"lat\":{:.5},\"lon\":{:.5},\
             \"alt_baro\":{:.0},\"gs\":{:.1},\"track\":{:.1},\"seen\":{:.1}",
            r.address,
            r.lat,
            r.lon,
            r.alt_m as f64 * 3.28084,
            r.speed_ms * 1.943844,
            r.track_deg,
            seen.elapsed().as_secs_f64()
        );
        if let Some(c) = r.category() {
            let _ = write!(s, ",\"category\":\"{c}\"");
        }
        s.push('}');
    }
    s.push(']');
    s
}
