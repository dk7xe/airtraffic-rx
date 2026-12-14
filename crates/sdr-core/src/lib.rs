//! Gemeinsame Grundlagen: IQ-Quellen und Konfiguration.
//!
//! IQ-Daten sind wie bei `rtl_sdr` interleaved unsigned 8 Bit (I, Q, I, Q, ...).

#[cfg(feature = "rtlsdr")]
pub mod rtlsdr;

use serde::Deserialize;
use std::error::Error;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

/// Quelle für rohe 8-Bit-IQ-Daten (Dongle oder Datei).
pub trait IqSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize>;
}

/// Liest eine mit `rtl_sdr` aufgezeichnete IQ-Datei.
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

/// Füllt `buf` vollständig (oder bis Dateiende). Gibt die gelesene Byteanzahl zurück.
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
    /// USB-Seriennummer (per `rtl_eeprom -s` setzen, damit die Zuordnung stabil bleibt).
    pub serial: String,
    pub center_hz: u32,
    pub sample_rate: u32,
    /// Tuner-Gain in 0,1 dB; `None` = AGC.
    #[serde(default)]
    pub gain_tenth_db: Option<i32>,
    #[serde(default)]
    pub ppm: i32,
    /// Nur OGN: Pfad zur `ldpc.cpp` der Referenz (Prüftabelle)
    #[serde(default)]
    pub ldpc_table: Option<String>,
}

/// Ausgabeoptionen. Port 0 = deaktiviert.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct OutputConfig {
    pub beast_port: u16,
    pub sbs_port: u16,
    /// Verzeichnis für `aircraft.json` (wird jede Sekunde aktualisiert)
    pub json_dir: Option<String>,
    /// Jede dekodierte Nachricht auf stdout ausgeben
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

/// TFT-Statusanzeige und GPS.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct StatusConfig {
    pub display: bool,
    /// z. B. "/dev/fb0"; ohne Angabe wird das TFT gesucht
    pub framebuffer: Option<String>,
    pub gps: bool,
    /// Adresse von gpsd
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

/// Webserver mit Karte. Port 0 = aus.
///
/// Sind Zertifikat und Schlüssel vorhanden, läuft die Karte per HTTPS auf
/// `https_port`, und `port` leitet dorthin weiter, solange das Zertifikat gültig
/// ist. Sonst liefert `port` die Karte per HTTP mit Warnhinweis.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct WebConfig {
    pub port: u16,
    pub https_port: u16,
    /// PEM-Dateien, siehe `deploy/make-cert.sh`
    pub tls_cert: String,
    pub tls_key: String,
    /// Stationsposition, solange das GPS keinen Fix hat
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
