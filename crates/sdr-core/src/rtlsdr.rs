//! RTL-SDR source using the C library `librtlsdr` (own minimal FFI).
//!
//! Prerequisite on the Pi: `sudo apt install librtlsdr-dev`
//! and a blacklist entry for the kernel module `dvb_usb_rtl28xxu`.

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

// The device is only ever used by one thread (one thread per dongle).
unsafe impl Send for RtlSdrSource {}

fn err(what: &str, code: c_int) -> io::Error {
    io::Error::new(io::ErrorKind::Other, format!("librtlsdr: {what} failed ({code})"))
}

fn check(what: &str, code: c_int) -> io::Result<()> {
    if code < 0 {
        Err(err(what, code))
    } else {
        Ok(())
    }
}

impl RtlSdrSource {
    /// Opens the dongle with the USB serial number given in `cfg.serial` and sets
    /// frequency, sample rate, gain and ppm.
    pub fn open(cfg: &DongleConfig) -> io::Result<Self> {
        let serial = CString::new(cfg.serial.as_str())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid serial number"))?;

        // SAFETY: all calls follow the librtlsdr API; `dev` is only used after a
        // successful `rtlsdr_open` and is closed in `Drop`.
        unsafe {
            let index = rtlsdr_get_index_by_serial(serial.as_ptr());
            if index < 0 {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("no dongle with serial number '{}' found ({index})", cfg.serial),
                ));
            }

            let mut dev: *mut c_void = std::ptr::null_mut();
            check("open", rtlsdr_open(&mut dev, index as u32))?;
            let src = Self { dev }; // from here on Drop closes the device on errors

            check("set_sample_rate", rtlsdr_set_sample_rate(dev, cfg.sample_rate))?;
            check("set_center_freq", rtlsdr_set_center_freq(dev, cfg.center_hz))?;

            // -2 means "value unchanged" and is not an error.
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
    /// `buf` should be a multiple of 512 bytes (e.g. 256 KiB).
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // librtlsdr requires multiples of 512 bytes.
        let len = (buf.len().min(i32::MAX as usize) / 512) * 512;
        if len == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "buffer must be at least 512 bytes",
            ));
        }
        let mut n: c_int = 0;
        // SAFETY: `buf` is at least `len` bytes long, `dev` is open.
        let r = unsafe { rtlsdr_read_sync(self.dev, buf.as_mut_ptr(), len as c_int, &mut n) };
        check("read_sync", r)?;
        Ok(n as usize)
    }
}

impl Drop for RtlSdrSource {
    fn drop(&mut self) {
        // SAFETY: `dev` comes from a successful `rtlsdr_open` and is only closed here.
        unsafe {
            rtlsdr_close(self.dev);
        }
    }
}
