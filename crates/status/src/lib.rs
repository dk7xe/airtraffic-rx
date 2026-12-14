//! Statusanzeige: gemeinsamer Zustand, GPS, Netzwerk und Ausgabe auf das TFT.

pub mod fb;
pub mod gps;
pub mod net;
pub mod screen;

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Daten des zuletzt empfangenen Signals.
#[derive(Debug, Clone)]
pub struct Beacon {
    pub protocol: &'static str,
    pub id: u32,
    pub callsign: Option<String>,
    /// Art des Luftfahrzeugs (Klartext)
    pub kind: Option<&'static str>,
    pub alt_ft: Option<i32>,
    pub speed_kt: Option<f64>,
    pub track_deg: Option<f64>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    /// Signalstärke 0-255
    pub signal: u8,
    pub received: Instant,
}

/// Ein verbundener Client eines Datendienstes.
#[derive(Debug, Clone, PartialEq)]
pub struct Client {
    pub service: &'static str,
    pub address: SocketAddr,
}

#[derive(Debug, Clone, Default)]
pub struct Status {
    pub gps: gps::GpsFix,
    /// Dongle für 1090 MHz liefert Daten
    pub adsb_online: bool,
    pub adsb_messages: u64,
    pub adsb_aircraft: usize,
    /// `None`, solange der Empfang nicht implementiert ist
    pub ogn_messages: Option<u64>,
    pub adsl_messages: Option<u64>,
    pub beacon: Option<Beacon>,
    pub hostname: Option<String>,
    pub ipv4: Option<String>,
    pub ipv6: Option<String>,
    pub internet: Option<bool>,
    /// Kabelnetz verbunden
    pub lan_up: bool,
    /// WLAN verbunden
    pub wlan_up: bool,
    /// Aktuelle Flugzeugliste im `aircraft.json`-Format (leer = keine Daten)
    pub aircraft_json: String,
    /// Bestehende TCP-Verbindungen zu den Datendiensten (SBS, Beast)
    pub clients: Vec<Client>,
    /// Browser, die die Webseite nutzen: Adresse und letzte Abfrage
    pub web_viewers: HashMap<IpAddr, Instant>,
    /// OGN-Flugzeuge als JSON-Array (leer = keine)
    pub ogn_json: String,
}

pub type Shared = Arc<Mutex<Status>>;
