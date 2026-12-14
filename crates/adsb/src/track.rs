//! Track-Manager: führt dekodierte Nachrichten je ICAO-Adresse zu Flugzeugzuständen zusammen.

use crate::cpr;
use crate::decode::{Kind, Message};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy)]
struct Cpr {
    lat: u32,
    lon: u32,
    t: f64,
}

#[derive(Debug, Clone)]
pub struct Track {
    pub icao: u32,
    pub callsign: Option<String>,
    /// Fahrzeugkategorie wie "A3"
    pub category: Option<String>,
    pub altitude_ft: Option<i32>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub speed_kt: Option<f64>,
    pub track_deg: Option<f64>,
    pub vrate_fpm: Option<i32>,
    pub messages: u64,
    /// Squawk, eine Oktalziffer je Stelle (Anzeige mit `{:04o}`)
    pub squawk: Option<u16>,
    /// Zuletzt gehörter, noch nicht bestätigter Squawk einer Radar-Antwort
    squawk_heard: Option<u16>,
    /// Pulsstärke der letzten Nachricht (siehe `demod::RawFrame::signal`)
    pub signal: u8,
    /// Zeit (Sekunden Stream-Zeit) der letzten Nachricht
    pub last_seen: f64,
    even: Option<Cpr>,
    odd: Option<Cpr>,
}

impl Track {
    fn new(icao: u32, now: f64) -> Self {
        Self {
            icao,
            callsign: None,
            category: None,
            altitude_ft: None,
            lat: None,
            lon: None,
            speed_kt: None,
            track_deg: None,
            vrate_fpm: None,
            messages: 0,
            squawk: None,
            squawk_heard: None,
            signal: 0,
            last_seen: now,
            even: None,
            odd: None,
        }
    }
}

/// Max. Zeitabstand zwischen even- und odd-Frame für globale CPR-Dekodierung.
const CPR_MAX_AGE_S: f64 = 10.0;

#[derive(Default)]
pub struct TrackManager {
    tracks: HashMap<u32, Track>,
}

impl TrackManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Übernimmt eine Nachricht; `now` ist die Stream-Zeit in Sekunden.
    pub fn update(&mut self, msg: &Message, now: f64) -> &Track {
        let t = self
            .tracks
            .entry(msg.icao)
            .or_insert_with(|| Track::new(msg.icao, now));
        t.messages += 1;
        t.last_seen = now;

        match &msg.kind {
            Kind::Identification { callsign, category } => {
                t.callsign = Some(callsign.clone());
                if category.is_some() {
                    t.category = category.clone();
                }
            }
            Kind::AirbornePosition {
                altitude_ft,
                odd,
                lat_cpr,
                lon_cpr,
            } => {
                if altitude_ft.is_some() {
                    t.altitude_ft = *altitude_ft;
                }
                let c = Cpr {
                    lat: *lat_cpr,
                    lon: *lon_cpr,
                    t: now,
                };
                if *odd {
                    t.odd = Some(c);
                } else {
                    t.even = Some(c);
                }
                if let (Some(e), Some(o)) = (t.even, t.odd) {
                    if (e.t - o.t).abs() <= CPR_MAX_AGE_S {
                        if let Some((la, lo)) =
                            cpr::decode_global((e.lat, e.lon), (o.lat, o.lon), o.t > e.t)
                        {
                            t.lat = Some(la);
                            t.lon = Some(lo);
                        }
                    }
                }
            }
            Kind::Velocity {
                speed_kt,
                track_deg,
                vrate_fpm,
            } => {
                if speed_kt.is_some() {
                    t.speed_kt = *speed_kt;
                    t.track_deg = *track_deg;
                }
                if vrate_fpm.is_some() {
                    t.vrate_fpm = *vrate_fpm;
                }
            }
            Kind::Squawk { squawk } => t.squawk = Some(*squawk),
            Kind::Other { .. } => {}
        }
        t
    }

    pub fn get(&self, icao: u32) -> Option<&Track> {
        self.tracks.get(&icao)
    }

    /// Squawk aus einer Radar-Antwort. Weil diese keine prüfbare CRC hat, gilt er erst,
    /// wenn er zweimal nacheinander gleich ankommt. `true`, wenn er sich dadurch ändert.
    pub fn hear_squawk(&mut self, icao: u32, squawk: u16) -> bool {
        let Some(t) = self.tracks.get_mut(&icao) else {
            return false;
        };
        let confirmed = t.squawk_heard.replace(squawk) == Some(squawk);
        let changed = confirmed && t.squawk != Some(squawk);
        if confirmed {
            t.squawk = Some(squawk);
        }
        changed
    }

    pub fn set_signal(&mut self, icao: u32, signal: u8) {
        if let Some(t) = self.tracks.get_mut(&icao) {
            t.signal = signal;
        }
    }

    /// Entfernt Tracks, die länger als `timeout` Sekunden nicht gehört wurden.
    pub fn expire(&mut self, now: f64, timeout: f64) {
        self.tracks.retain(|_, t| now - t.last_seen <= timeout);
    }

    pub fn iter(&self) -> impl Iterator<Item = &Track> {
        self.tracks.values()
    }

    pub fn len(&self) -> usize {
        self.tracks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::decode;
    use crate::from_hex;

    fn msg(hex: &str) -> Message {
        let mut f = [0u8; 14];
        f.copy_from_slice(&from_hex(hex));
        decode(&f).unwrap()
    }

    #[test]
    fn combines_position_pair() {
        let mut tm = TrackManager::new();
        tm.update(&msg("8D40621D58C382D690C8AC2863A7"), 1.0);
        let t = tm.update(&msg("8D40621D58C386435CC412692AD6"), 2.0);
        assert_eq!(t.altitude_ft, Some(38000));
        assert!(t.lat.is_some() && t.lon.is_some());
        assert!((t.lat.unwrap() - 52.2657).abs() < 0.02);
    }

    #[test]
    fn accepts_squawk_only_when_repeated() {
        let mut tm = TrackManager::new();
        tm.update(&msg("8D4840D6202CC371C32CE0576098"), 0.0);
        assert!(!tm.hear_squawk(0x4840D6, 0o7000));
        assert!(!tm.hear_squawk(0x4840D6, 0o1234));
        assert!(tm.hear_squawk(0x4840D6, 0o1234));
        assert_eq!(tm.get(0x4840D6).unwrap().squawk, Some(0o1234));
        assert!(!tm.hear_squawk(0x4840D6, 0o1234));
        assert!(!tm.hear_squawk(0x000001, 0o1234));
    }

    #[test]
    fn expires_old_tracks() {
        let mut tm = TrackManager::new();
        tm.update(&msg("8D4840D6202CC371C32CE0576098"), 0.0);
        assert_eq!(tm.len(), 1);
        tm.expire(100.0, 60.0);
        assert!(tm.is_empty());
    }
}
