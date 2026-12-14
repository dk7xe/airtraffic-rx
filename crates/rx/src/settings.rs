//! Settings that can be changed in the web interface. They are kept in `settings.json`
//! next to the configuration file and override the values from there; the
//! configuration file itself is never written. Changing them needs the password
//! whose hash is stored in `password.hash`.

use aws_lc_rs::pbkdf2;
use sdr_core::Config;
use serde::{Deserialize, Serialize};
use status::Status;
use std::io::Write;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const SETTINGS_FILE: &str = "settings.json";
pub const PASSWORD_FILE: &str = "password.hash";
pub const MIN_PASSWORD: usize = 8;

/// Gain steps of the E4000 tuner in 0.1 dB.
pub const GAINS: [i32; 14] = [
    -10, 15, 40, 65, 90, 115, 140, 165, 190, 215, 240, 290, 340, 420,
];

/// Most entries in the list of ignored addresses.
const MAX_IGNORED: usize = 200;

const ALGORITHM: pbkdf2::Algorithm = pbkdf2::PBKDF2_HMAC_SHA256;
const ITERATIONS: u32 = 200_000;
/// After this many wrong passwords further attempts are refused for a while.
const MAX_FAILURES: u32 = 5;
const LOCKOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dongle {
    /// `None` = automatic gain
    pub gain_tenth_db: Option<i32>,
    pub ppm: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ogn {
    pub enabled: bool,
    pub gain_tenth_db: Option<i32>,
    pub ppm: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// GPS position; the fixed position stands in until there is a fix
    Gps,
    /// always the fixed position
    Fixed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Position {
    pub source: Source,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    /// metres above sea level
    pub alt_m: Option<f64>,
}

impl Position {
    pub fn coordinates(&self) -> Option<(f64, f64)> {
        self.lat.zip(self.lon)
    }
}

/// Popup in the browser when an aircraft comes close to the station.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Warning {
    pub enabled: bool,
    pub radius_km: f64,
    /// highest height above the station; everything lower counts
    pub height_m: f64,
    /// addresses (6 hex digits) that never cause a warning, e.g. the own tracker
    #[serde(default)]
    pub ignore: Vec<String>,
}

/// Units on the web page and the display. The stored values are always metric.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Units {
    /// km, m, km/h
    #[default]
    Metric,
    /// nautical miles, feet, knots
    Nautical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    #[serde(default)]
    pub units: Units,
    pub adsb: Dongle,
    /// `None` without an `[ogn]` section in the configuration
    pub ogn: Option<Ogn>,
    /// TFT status display
    pub display: bool,
    /// airspaces on the map
    #[serde(default = "yes")]
    pub airspaces: bool,
    pub position: Position,
    pub warning: Warning,
}

impl Settings {
    pub fn from_config(cfg: &Config) -> Self {
        let dongle = |d: &sdr_core::DongleConfig| (d.gain_tenth_db, d.ppm);
        let (gain_tenth_db, ppm) = cfg.adsb.as_ref().map(dongle).unwrap_or((None, 0));
        Self {
            units: Units::default(),
            adsb: Dongle { gain_tenth_db, ppm },
            ogn: cfg.ogn.as_ref().map(|d| Ogn {
                enabled: true,
                gain_tenth_db: d.gain_tenth_db,
                ppm: d.ppm,
            }),
            display: cfg.status.display,
            airspaces: true,
            position: Position {
                source: Source::Gps,
                lat: cfg.web.station_lat,
                lon: cfg.web.station_lon,
                alt_m: None,
            },
            warning: Warning {
                enabled: true,
                radius_km: 5.0,
                height_m: 500.0,
                ignore: Vec::new(),
            },
        }
    }

    /// Hands the settings that need no restart to the display.
    pub fn show_on(&self, status: &mut Status) {
        let p = &self.position;
        status.fixed_position = (p.source == Source::Fixed)
            .then(|| p.coordinates())
            .flatten();
        status.metric = self.units == Units::Metric;
    }

    /// Writes the receiver and display settings into the configuration.
    pub fn apply(&self, cfg: &mut Config) {
        if let Some(d) = cfg.adsb.as_mut() {
            d.gain_tenth_db = self.adsb.gain_tenth_db;
            d.ppm = self.adsb.ppm;
        }
        match &self.ogn {
            Some(ogn) if !ogn.enabled => cfg.ogn = None,
            Some(ogn) => {
                if let Some(d) = cfg.ogn.as_mut() {
                    d.gain_tenth_db = ogn.gain_tenth_db;
                    d.ppm = ogn.ppm;
                }
            }
            None => {}
        }
        cfg.status.display = self.display;
    }

    pub fn validate(&self) -> Result<(), String> {
        let check = |ok: bool, what: &str| if ok { Ok(()) } else { Err(what.to_string()) };
        let gain = |g: Option<i32>| g.is_none_or(|g| (-100..=500).contains(&g));
        let ppm = |p: i32| (-200..=200).contains(&p);
        check(gain(self.adsb.gain_tenth_db), "ADS-B gain out of range")?;
        check(ppm(self.adsb.ppm), "ADS-B ppm must be between -200 and 200")?;
        if let Some(o) = &self.ogn {
            check(gain(o.gain_tenth_db), "OGN gain out of range")?;
            check(ppm(o.ppm), "OGN ppm must be between -200 and 200")?;
        }
        let p = &self.position;
        check(
            p.lat.is_none_or(|v| (-90.0..=90.0).contains(&v)),
            "latitude must be between -90 and 90",
        )?;
        check(
            p.lon.is_none_or(|v| (-180.0..=180.0).contains(&v)),
            "longitude must be between -180 and 180",
        )?;
        check(
            p.lat.is_some() == p.lon.is_some(),
            "enter both latitude and longitude, or neither",
        )?;
        check(
            p.source == Source::Gps || p.coordinates().is_some(),
            "a fixed position needs latitude and longitude",
        )?;
        check(
            p.alt_m.is_none_or(|v| (-500.0..=10_000.0).contains(&v)),
            "altitude must be between -500 and 10000 m",
        )?;
        let w = &self.warning;
        check(
            (0.1..=500.0).contains(&w.radius_km),
            "radius must be between 0.1 and 500 km",
        )?;
        check(
            (10.0..=20_000.0).contains(&w.height_m),
            "height must be between 10 and 20000 m",
        )?;
        check(
            w.ignore.len() <= MAX_IGNORED,
            "too many ignored addresses (at most 200)",
        )?;
        match w
            .ignore
            .iter()
            .find(|a| a.len() != 6 || !a.bytes().all(|c| c.is_ascii_hexdigit()))
        {
            Some(a) => Err(format!("\"{a}\" is not an address of 6 hex digits")),
            None => Ok(()),
        }
    }

    /// Whether going from `self` to `new` only takes effect after a restart.
    fn needs_restart(&self, new: &Self) -> bool {
        self.adsb != new.adsb || self.ogn != new.ogn || self.display != new.display
    }
}

fn yes() -> bool {
    true
}

#[derive(Debug, PartialEq)]
pub enum SaveError {
    NoPassword,
    WrongPassword,
    TooManyAttempts,
    Invalid(String),
    Io(String),
}

/// The settings in use and where they are stored.
pub struct Store {
    dir: PathBuf,
    current: Mutex<Settings>,
    /// wrong passwords in a row and, after too many, the end of the lockout
    failures: Mutex<(u32, Option<Instant>)>,
}

impl Store {
    /// Takes `settings.json` from `dir` if there is a valid one, else `defaults`.
    pub fn open(dir: &Path, defaults: Settings) -> Self {
        let path = dir.join(SETTINGS_FILE);
        let loaded = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str::<Settings>(&text)
                .map_err(|e| e.to_string())
                .and_then(|mut s| {
                    s.validate()?;
                    // Which dongles exist is decided by the configuration file.
                    if s.ogn.is_none() || defaults.ogn.is_none() {
                        s.ogn = defaults.ogn.clone();
                    }
                    Ok(s)
                })
                .map_err(|e| log::warn!("ignoring {}: {e}", path.display()))
                .ok(),
            Err(_) => None,
        };
        Self {
            dir: dir.to_path_buf(),
            current: Mutex::new(loaded.unwrap_or(defaults)),
            failures: Mutex::default(),
        }
    }

    /// Directory of the settings and of the other files next to the configuration.
    pub fn directory(&self) -> &Path {
        &self.dir
    }

    pub fn get(&self) -> Settings {
        self.current.lock().unwrap().clone()
    }

    pub fn has_password(&self) -> bool {
        self.dir.join(PASSWORD_FILE).exists()
    }

    fn check_password(&self, password: &str) -> Result<(), SaveError> {
        // The lock is held while hashing, so attempts cannot be made in parallel.
        let mut failures = self.failures.lock().unwrap();
        if failures.1.is_some_and(|until| Instant::now() < until) {
            return Err(SaveError::TooManyAttempts);
        }
        let stored = std::fs::read_to_string(self.dir.join(PASSWORD_FILE))
            .map_err(|_| SaveError::NoPassword)?;
        if verify_password(stored.trim(), password) {
            *failures = (0, None);
            return Ok(());
        }
        failures.0 += 1;
        if failures.0 >= MAX_FAILURES {
            *failures = (0, Some(Instant::now() + LOCKOUT));
        }
        log::warn!("settings: wrong password");
        Err(SaveError::WrongPassword)
    }

    /// Checks password and values and stores them. `true` if the program has to be
    /// restarted for them to take effect.
    pub fn save(&self, password: &str, mut new: Settings) -> Result<bool, SaveError> {
        self.check_password(password)?;
        let ignore = &mut new.warning.ignore;
        ignore.iter_mut().for_each(|a| *a = a.trim().to_ascii_uppercase());
        ignore.sort();
        ignore.dedup();
        new.validate().map_err(SaveError::Invalid)?;
        let mut current = self.current.lock().unwrap();
        if new.ogn.is_some() != current.ogn.is_some() {
            return Err(SaveError::Invalid("unknown dongle".into()));
        }
        let text = serde_json::to_string_pretty(&new).map_err(|e| SaveError::Io(e.to_string()))?;
        write_private(&self.dir.join(SETTINGS_FILE), &text)
            .map_err(|e| SaveError::Io(e.to_string()))?;
        let restart = current.needs_restart(&new);
        *current = new;
        Ok(restart)
    }
}

/// Writes a file that only the own user can read, replacing it in one step.
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(&tmp)?.write_all(text.as_bytes())?;
    std::fs::rename(tmp, path)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

/// `pbkdf2-sha256$iterations$salt$hash`
fn hash_password(password: &str) -> Result<String, String> {
    let mut salt = [0u8; 16];
    aws_lc_rs::rand::fill(&mut salt).map_err(|_| "no random numbers available")?;
    let mut hash = [0u8; 32];
    let iterations = NonZeroU32::new(ITERATIONS).ok_or("iterations")?;
    pbkdf2::derive(ALGORITHM, iterations, &salt, password.as_bytes(), &mut hash);
    Ok(format!(
        "pbkdf2-sha256${ITERATIONS}${}${}",
        hex(&salt),
        hex(&hash)
    ))
}

fn verify_password(stored: &str, password: &str) -> bool {
    let parts: Vec<&str> = stored.split('$').collect();
    let ["pbkdf2-sha256", iterations, salt, hash] = parts[..] else {
        return false;
    };
    let (Ok(iterations), Some(salt), Some(hash)) =
        (iterations.parse::<NonZeroU32>(), unhex(salt), unhex(hash))
    else {
        return false;
    };
    pbkdf2::verify(ALGORITHM, iterations, &salt, password.as_bytes(), &hash).is_ok()
}

pub fn set_password(dir: &Path, password: &str) -> Result<(), String> {
    if password.chars().count() < MIN_PASSWORD {
        return Err(format!("the password needs at least {MIN_PASSWORD} characters"));
    }
    let path = dir.join(PASSWORD_FILE);
    write_private(&path, &hash_password(password)?).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn config() -> Config {
        toml_config(
            "[adsb]\nserial='A'\ncenter_hz=1\nsample_rate=2\ngain_tenth_db=420\n\
             [ogn]\nserial='B'\ncenter_hz=1\nsample_rate=2\n",
        )
    }

    fn toml_config(text: &str) -> Config {
        let path = directory("config").join("config.toml");
        std::fs::write(&path, text).unwrap();
        Config::load(path).unwrap()
    }

    pub(crate) fn directory(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "airtraffic-settings-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn saving_needs_the_password_and_valid_values() {
        let dir = directory("save");
        let store = Store::open(&dir, Settings::from_config(&config()));
        let mut new = store.get();
        new.warning.radius_km = 12.0;
        assert_eq!(store.save("secret-pass", new.clone()), Err(SaveError::NoPassword));
        assert!(set_password(&dir, "short").is_err());
        set_password(&dir, "secret-pass").unwrap();
        assert_eq!(store.save("wrong", new.clone()), Err(SaveError::WrongPassword));

        // only the warning changed: no restart needed
        assert_eq!(store.save("secret-pass", new.clone()), Ok(false));
        new.adsb.ppm = 3;
        assert_eq!(store.save("secret-pass", new.clone()), Ok(true));
        new.position.source = Source::Fixed;
        assert!(matches!(
            store.save("secret-pass", new.clone()),
            Err(SaveError::Invalid(_))
        ));

        // the stored values win over the configuration at the next start
        let reopened = Store::open(&dir, Settings::from_config(&config()));
        assert_eq!(reopened.get().warning.radius_km, 12.0);
        let mut cfg = config();
        reopened.get().apply(&mut cfg);
        assert_eq!(cfg.adsb.unwrap().ppm, 3);
        assert!(cfg.ogn.is_some());
    }

    #[test]
    fn ignored_addresses_are_normalised_and_checked() {
        let dir = directory("ignore");
        set_password(&dir, "secret-pass").unwrap();
        let store = Store::open(&dir, Settings::from_config(&config()));
        let mut new = store.get();
        new.warning.ignore = vec![" 94a156".into(), "3C6444".into(), "94A156".into()];
        assert_eq!(store.save("secret-pass", new.clone()), Ok(false));
        assert_eq!(store.get().warning.ignore, ["3C6444", "94A156"]);
        new.warning.ignore = vec!["D-1234".into()];
        assert!(matches!(
            store.save("secret-pass", new),
            Err(SaveError::Invalid(_))
        ));
    }

    #[test]
    fn locks_after_wrong_passwords() {
        let dir = directory("lock");
        set_password(&dir, "secret-pass").unwrap();
        let store = Store::open(&dir, Settings::from_config(&config()));
        for _ in 0..MAX_FAILURES {
            assert_eq!(store.save("wrong", store.get()), Err(SaveError::WrongPassword));
        }
        assert_eq!(
            store.save("secret-pass", store.get()),
            Err(SaveError::TooManyAttempts)
        );
    }

    #[test]
    fn disabling_ogn_removes_the_dongle() {
        let mut settings = Settings::from_config(&config());
        settings.ogn.as_mut().unwrap().enabled = false;
        let mut cfg = config();
        settings.apply(&mut cfg);
        assert!(cfg.ogn.is_none());
    }
}
