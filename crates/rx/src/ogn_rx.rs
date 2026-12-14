//! Reception on the second dongle: decode OGN and ADS-L and supply status and map.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use adsb::category;
use ogn::adsl;
use ogn::demod::{Demodulator, Protocol, CENTER_HZ, SAMPLE_RATE};
use ogn::ldpc::Ldpc;
use ogn::packet::{self, Details, Report};
use sdr_core::rtlsdr::RtlSdrSource;
use sdr_core::{read_full, DongleConfig};
use serde_json::{json, Value};
use status::{Beacon, Shared};

const TIMEOUT: Duration = Duration::from_secs(60);

/// key: (protocol, address)
type Aircraft = HashMap<(&'static str, u32), Entry>;

struct Entry {
    report: Report,
    seen: Instant,
    messages: u64,
    signal: u8,
}

fn load_code(path: &str) -> Result<Ldpc, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    Ldpc::from_source(&text).map_err(|e| format!("{path}: {e}"))
}

/// Starts the OGN reception in its own thread.
pub fn spawn(cfg: DongleConfig, shared: Shared) {
    let path = cfg.ldpc_table.clone().unwrap_or_else(|| "ldpc.cpp".into());
    let code = load_code(&path)
        .map_err(|e| log::warn!("OGN disabled (ADS-L still runs), LDPC table missing: {e}"))
        .ok();
    if cfg.sample_rate != SAMPLE_RATE || cfg.center_hz != CENTER_HZ {
        log::warn!("OGN/ADS-L disabled: requires {CENTER_HZ} Hz and {SAMPLE_RATE} S/s");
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
                log::info!("OGN dongle '{}' opened: {} Hz", cfg.serial, cfg.center_hz);
                loop {
                    let n = match read_full(&mut src, &mut buf) {
                        Ok(0) => break,
                        Ok(n) => n,
                        Err(e) => {
                            log::error!("OGN reception stopped: {e}");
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
                            "{name} {:06X} channel {} {} m",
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
                            speed_kt: r.speed_ms.map(|v| v * 1.943844),
                            track_deg: r.track_deg,
                            lat: Some(r.lat),
                            lon: Some(r.lon),
                            signal: f.signal,
                            received: Instant::now(),
                        };
                        let messages = aircraft.get(&(name, r.address)).map_or(0, |e| e.messages);
                        aircraft.insert(
                            (name, r.address),
                            Entry {
                                report: r,
                                seen: Instant::now(),
                                messages: messages + 1,
                                signal: f.signal,
                            },
                        );
                        let mut s = shared.lock().unwrap();
                        match f.protocol {
                            Protocol::Ogn => s.ogn_messages = s.ogn_messages.map(|n| n + 1),
                            Protocol::Adsl => s.adsl_messages = s.adsl_messages.map(|n| n + 1),
                        }
                        s.beacon = Some(beacon);
                    }

                    aircraft.retain(|_, e| e.seen.elapsed() <= TIMEOUT);
                    shared.lock().unwrap().ogn_json = to_json(&aircraft);
                }
            }
            Err(e) => log::error!("OGN dongle: {e}"),
        }
        shared.lock().unwrap().ogn_json.clear();
        std::thread::sleep(Duration::from_secs(5));
    }
}

/// JSON array in the style of `aircraft.json` for map and table. Missing values
/// are left out.
fn to_json(aircraft: &Aircraft) -> String {
    let list: Vec<Value> = aircraft
        .iter()
        .map(|((name, _), e)| entry_json(name, e))
        .collect();
    Value::Array(list).to_string()
}

fn entry_json(name: &str, e: &Entry) -> Value {
    let r = &e.report;
    let round = |v: f64, factor: f64| (v * factor).round() / factor;
    let feet = |m: f64| (m * 3.28084).round();
    let mut j = json!({
        "hex": format!("{}-{:06x}", name.to_lowercase().replace('-', ""), r.address),
        "source": name,
        "lat": round(r.lat, 1e5),
        "lon": round(r.lon, 1e5),
        "alt_baro": feet(r.alt_m as f64),
        "messages": e.messages,
        // level relative to the full scale of the dongle
        "rssi": round(20.0 * (e.signal.max(1) as f64 / 255.0).log10(), 10.0),
        "seen": round(e.seen.elapsed().as_secs_f64(), 10.0),
    });
    let mut add = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            j[key] = value;
        }
    };
    add("category", r.category.map(Value::from));
    add("gs", r.speed_ms.map(|v| round(v * 1.943844, 10.0).into()));
    add("track", r.track_deg.map(|v| round(v, 10.0).into()));
    add("baro_rate", r.climb_ms.map(|v| (v * 196.8504).round().into()));
    let label = |names: &[&'static str], code: u8| {
        names
            .get(code as usize)
            .filter(|n| !n.is_empty())
            .map(|n| Value::from(*n))
    };
    match r.details {
        Details::Ogn {
            relay,
            turn_dps,
            dop,
            fix_quality,
            fix_3d,
            baro_diff_m,
        } => {
            add("addr_type", label(&["Random", "ICAO", "FLARM", "OGN"], r.address_type));
            add("relay", Some(relay.into()));
            add("turn_rate", turn_dps.map(|v| round(v, 10.0).into()));
            add("dop", dop.map(|v| round(v, 10.0).into()));
            let kind = if fix_quality == 2 { " DGPS" } else { "" };
            let fix = format!("{}{kind}", if fix_3d { "3D" } else { "2D" });
            add("fix", (fix_quality != 0).then(|| fix.into()));
            add("alt_std", baro_diff_m.map(|d| feet((r.alt_m + d) as f64).into()));
        }
        Details::Adsl {
            flight_state,
            emergency,
            sil,
            sda,
            nic,
            h_acc,
            v_acc,
            vel_acc,
        } => {
            let addr_type = match r.address_type {
                0 => Some("Random"),
                5 => Some("ICAO"),
                6 => Some("FLARM"),
                7 => Some("OGN"),
                8 => Some("FANET"),
                9.. => Some("Manufacturer"),
                _ => None,
            };
            add("addr_type", addr_type.map(Value::from));
            add("state", label(&["", "Ground", "Airborne"], flight_state));
            add(
                "emergency",
                label(
                    &[
                        "",
                        "None",
                        "General",
                        "Medical",
                        "No radio",
                        "Unlawful interference",
                        "Downed",
                    ],
                    emergency,
                ),
            );
            add(
                "h_acc",
                label(
                    &[
                        "", "< 0.5 NM", "< 0.3 NM", "< 0.1 NM", "< 0.05 NM", "< 30 m", "< 10 m",
                        "< 3 m",
                    ],
                    h_acc,
                ),
            );
            add("v_acc", label(&["", "< 150 m", "< 45 m", "< 10 m"], v_acc));
            add("vel_acc", label(&["", "< 10 m/s", "< 3 m/s", "< 1 m/s"], vel_acc));
            add("nic", (nic != 0).then(|| nic.into()));
            add("sil", Some(sil.into()));
            add("sda", label(&["none", "D", "C", "B"], sda));
        }
    }
    j
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_protocol_specific_fields() {
        let entry = Entry {
            report: Report {
                address: 0xABCDEF,
                address_type: 5,
                lat: 48.0,
                lon: 11.0,
                alt_m: 1000,
                speed_ms: Some(10.0),
                track_deg: None,
                climb_ms: None,
                category: Some("B1"),
                details: Details::Adsl {
                    flight_state: 2,
                    emergency: 1,
                    sil: 0,
                    sda: 0,
                    nic: 0,
                    h_acc: 6,
                    v_acc: 0,
                    vel_acc: 3,
                },
            },
            seen: Instant::now(),
            messages: 3,
            signal: 128,
        };
        let j = entry_json("ADS-L", &entry);
        assert_eq!(j["hex"], "adsl-abcdef");
        assert_eq!((&j["addr_type"], &j["state"]), (&json!("ICAO"), &json!("Airborne")));
        assert_eq!((&j["emergency"], &j["h_acc"]), (&json!("None"), &json!("< 10 m")));
        assert_eq!((&j["messages"], &j["alt_baro"]), (&json!(3), &json!(3281.0)));
        for absent in ["track", "baro_rate", "v_acc", "nic", "relay", "dop"] {
            assert!(j.get(absent).is_none(), "{absent}");
        }
    }
}
