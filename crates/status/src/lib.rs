//! Status display: shared state, GPS, network and output to the TFT.

pub mod fb;
pub mod gps;
pub mod net;
pub mod screen;

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Data of the signal received last.
#[derive(Debug, Clone)]
pub struct Beacon {
    pub protocol: &'static str,
    pub id: u32,
    pub callsign: Option<String>,
    /// kind of aircraft (plain text)
    pub kind: Option<&'static str>,
    pub alt_ft: Option<i32>,
    pub speed_kt: Option<f64>,
    pub track_deg: Option<f64>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    /// signal strength 0-255
    pub signal: u8,
    pub received: Instant,
}

/// A client connected to one of the data services.
#[derive(Debug, Clone, PartialEq)]
pub struct Client {
    pub service: &'static str,
    pub address: SocketAddr,
}

#[derive(Debug, Clone, Default)]
pub struct Status {
    pub gps: gps::GpsFix,
    /// position set by the user that replaces the GPS position
    pub fixed_position: Option<(f64, f64)>,
    /// show km, m and km/h instead of nautical miles, feet and knots
    pub metric: bool,
    /// the 1090 MHz dongle delivers data
    pub adsb_online: bool,
    pub adsb_messages: u64,
    pub adsb_aircraft: usize,
    /// `None` while the reception is not running
    pub ogn_messages: Option<u64>,
    pub adsl_messages: Option<u64>,
    pub beacon: Option<Beacon>,
    pub hostname: Option<String>,
    pub ipv4: Option<String>,
    pub ipv6: Option<String>,
    pub internet: Option<bool>,
    /// wired network connected
    pub lan_up: bool,
    /// WLAN connected
    pub wlan_up: bool,
    /// current aircraft list in `aircraft.json` format (empty = no data)
    pub aircraft_json: String,
    /// established TCP connections to the data services (SBS, Beast)
    pub clients: Vec<Client>,
    /// browsers using the web page: address and time of the last request
    pub web_viewers: HashMap<IpAddr, Instant>,
    /// OGN aircraft as a JSON array (empty = none)
    pub ogn_json: String,
}

pub type Shared = Arc<Mutex<Status>>;
