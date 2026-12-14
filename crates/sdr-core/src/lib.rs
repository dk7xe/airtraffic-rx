//! Common basics: IQ sources and configuration.
//!
//! As with `rtl_sdr`, IQ data is interleaved unsigned 8 bit (I, Q, I, Q, ...).

#[cfg(feature = "rtlsdr")]
pub mod rtlsdr;

use serde::Deserialize;
use std::error::Error;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

/// Source of raw 8-bit IQ data (dongle or file).
pub trait IqSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize>;
}

/// Reads an IQ file recorded with `rtl_sdr`.
pub struct FileSource(File);

impl FileSource {
    pub fn open<P: AsRef<Path>>(path: P) -> io::Result<Self> {
        Ok(Self(File::open(path)?))
    }
}

impl IqSource for FileSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        Read::read(&mut self.0, buf)
    }
}

/// Fills `buf` completely (or until end of file). Returns the number of bytes read.
pub fn read_full(src: &mut dyn IqSource, buf: &mut [u8]) -> io::Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        let n = src.read(&mut buf[total..])?;
        if n == 0 {
            break;
        }
        total += n;
    }
    Ok(total)
}

#[derive(Debug, Clone, Deserialize)]
pub struct DongleConfig {
    /// USB serial number (set with `rtl_eeprom -s`, so that the assignment stays stable).
    pub serial: String,
    pub center_hz: u32,
    pub sample_rate: u32,
    /// Tuner gain in 0.1 dB; `None` = AGC.
    #[serde(default)]
    pub gain_tenth_db: Option<i32>,
    #[serde(default)]
    pub ppm: i32,
    /// OGN only: path to the `ldpc.cpp` of the reference (parity check table)
    #[serde(default)]
    pub ldpc_table: Option<String>,
}

/// Output options. Port 0 = disabled.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct OutputConfig {
    pub beast_port: u16,
    pub sbs_port: u16,
    /// directory for `aircraft.json` (updated every second)
    pub json_dir: Option<String>,
    /// print every decoded message to stdout
    pub print: bool,
}

impl Default for OutputConfig {
    fn default() -> Self {
        Self {
            beast_port: 30005,
            sbs_port: 30003,
            json_dir: None,
            print: false,
        }
    }
}

/// TFT status display and GPS.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct StatusConfig {
    pub display: bool,
    /// e.g. "/dev/fb0"; if not given, the TFT is searched for
    pub framebuffer: Option<String>,
    pub gps: bool,
    /// address of gpsd
    pub gpsd: String,
}

impl Default for StatusConfig {
    fn default() -> Self {
        Self {
            display: true,
            framebuffer: None,
            gps: true,
            gpsd: "127.0.0.1:2947".into(),
        }
    }
}

/// Web server with map. Port 0 = off.
///
/// If certificate and key exist, the map is served over HTTPS on `https_port`,
/// and `port` redirects there as long as the certificate is valid. Otherwise
/// `port` serves the map over HTTP with a warning.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct WebConfig {
    pub port: u16,
    pub https_port: u16,
    /// PEM files, see `deploy/make-cert.sh`
    pub tls_cert: String,
    pub tls_key: String,
    /// station position while the GPS has no fix
    pub station_lat: Option<f64>,
    pub station_lon: Option<f64>,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            port: 8080,
            https_port: 8443,
            tls_cert: "cert.pem".into(),
            tls_key: "key.pem".into(),
            station_lat: None,
            station_lon: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub adsb: Option<DongleConfig>,
    pub ogn: Option<DongleConfig>,
    #[serde(default)]
    pub output: OutputConfig,
    #[serde(default)]
    pub status: StatusConfig,
    #[serde(default)]
    pub web: WebConfig,
}

impl Config {
    pub fn load<P: AsRef<Path>>(path: P) -> Result<Self, Box<dyn Error>> {
        let text = std::fs::read_to_string(path)?;
        Ok(toml::from_str(&text)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_example_config() {
        let text = include_str!("../../../config.example.toml");
        let cfg: Config = toml::from_str(text).unwrap();
        assert_eq!(cfg.adsb.unwrap().center_hz, 1_090_000_000);
        assert_eq!(cfg.ogn.unwrap().sample_rate, 2_000_000);
    }
}
