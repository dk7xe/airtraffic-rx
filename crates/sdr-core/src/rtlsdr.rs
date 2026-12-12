//! RTL-SDR-Quelle über die C-Bibliothek `librtlsdr` (eigenes, minimales FFI).
//!
//! Voraussetzung auf dem Pi: `sudo apt install librtlsdr-dev`
//! sowie Blacklist des Kernelmoduls `dvb_usb_rtl28xxu`.

use crate::{DongleConfig, IqSource};
use std::ffi::{c_char, c_int, c_uchar, c_void, CString};
use std::io;

#[link(name = "rtlsdr")]
extern "C" {
    fn rtlsdr_get_index_by_serial(serial: *const c_char) -> c_int;
    fn rtlsdr_open(dev: *mut *mut c_void, index: u32) -> c_int;
    fn rtlsdr_close(dev: *mut c_void) -> c_int;
    fn rtlsdr_set_center_freq(dev: *mut c_void, freq: u32) -> c_int;
    fn rtlsdr_set_sample_rate(dev: *mut c_void, rate: u32) -> c_int;
    fn rtlsdr_set_freq_correction(dev: *mut c_void, ppm: c_int) -> c_int;
    fn rtlsdr_set_tuner_gain_mode(dev: *mut c_void, manual: c_int) -> c_int;
    fn rtlsdr_set_tuner_gain(dev: *mut c_void, gain: c_int) -> c_int;
    fn rtlsdr_reset_buffer(dev: *mut c_void) -> c_int;
    fn rtlsdr_read_sync(
        dev: *mut c_void,
        buf: *mut c_uchar,
        len: c_int,
        n_read: *mut c_int,
    ) -> c_int;
}

pub struct RtlSdrSource {
    dev: *mut c_void,
}

// Das Gerät wird immer nur von einem Thread benutzt (ein Thread pro Dongle).
unsafe impl Send for RtlSdrSource {}

fn err(what: &str, code: c_int) -> io::Error {
    io::Error::new(io::ErrorKind::Other, format!("librtlsdr: {what} fehlgeschlagen ({code})"))
}

fn check(what: &str, code: c_int) -> io::Result<()> {
    if code < 0 {
        Err(err(what, code))
    } else {
        Ok(())
    }
}

impl RtlSdrSource {
    /// Öffnet den Dongle mit der in `cfg.serial` angegebenen USB-Seriennummer
    /// und konfiguriert Frequenz, Samplerate, Gain und ppm.
    pub fn open(cfg: &DongleConfig) -> io::Result<Self> {
        let serial = CString::new(cfg.serial.as_str())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "ungültige Seriennummer"))?;

        // SAFETY: Alle Aufrufe folgen der librtlsdr-API; `dev` wird nur nach
        // erfolgreichem `rtlsdr_open` verwendet und in `Drop` geschlossen.
        unsafe {
            let index = rtlsdr_get_index_by_serial(serial.as_ptr());
            if index < 0 {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("Dongle mit Seriennummer '{}' nicht gefunden ({index})", cfg.serial),
                ));
            }

            let mut dev: *mut c_void = std::ptr::null_mut();
            check("open", rtlsdr_open(&mut dev, index as u32))?;
            let src = Self { dev }; // ab hier schließt Drop das Gerät bei Fehlern

            check("set_sample_rate", rtlsdr_set_sample_rate(dev, cfg.sample_rate))?;
            check("set_center_freq", rtlsdr_set_center_freq(dev, cfg.center_hz))?;

            // -2 bedeutet "Wert unverändert" und ist kein Fehler.
            let r = rtlsdr_set_freq_correction(dev, cfg.ppm);
            if r < 0 && r != -2 {
                return Err(err("set_freq_correction", r));
            }

            match cfg.gain_tenth_db {
                Some(g) => {
                    check("set_tuner_gain_mode", rtlsdr_set_tuner_gain_mode(dev, 1))?;
                    check("set_tuner_gain", rtlsdr_set_tuner_gain(dev, g))?;
                }
                None => check("set_tuner_gain_mode", rtlsdr_set_tuner_gain_mode(dev, 0))?,
            }

            check("reset_buffer", rtlsdr_reset_buffer(dev))?;
            Ok(src)
        }
    }
}

impl IqSource for RtlSdrSource {
    /// `buf` sollte ein Vielfaches von 512 Bytes sein (z. B. 256 KiB).
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // librtlsdr verlangt Vielfache von 512 Bytes.
        let len = (buf.len().min(i32::MAX as usize) / 512) * 512;
        if len == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Puffer muss mindestens 512 Bytes groß sein",
            ));
        }
        let mut n: c_int = 0;
        // SAFETY: `buf` ist mindestens `len` Bytes groß, `dev` ist geöffnet.
        let r = unsafe { rtlsdr_read_sync(self.dev, buf.as_mut_ptr(), len as c_int, &mut n) };
        check("read_sync", r)?;
        Ok(n as usize)
    }
}

impl Drop for RtlSdrSource {
    fn drop(&mut self) {
        // SAFETY: `dev` stammt aus erfolgreichem `rtlsdr_open` und wird nur hier geschlossen.
        unsafe {
            rtlsdr_close(self.dev);
        }
    }
}
