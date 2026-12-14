//! FSK demodulator for OGN and ADS-L on both channels from a 2 MS/s stream around 868.3 MHz.
//!
//! Per channel: mix to 0 Hz, low pass, decimate to 500 kS/s, FM discriminator,
//! average over one chip (5 samples), sync word search, Manchester, LDPC (OGN) or CRC (ADS-L).

use crate::adsl;
use crate::ldpc::{Ldpc, BITS, BYTES};
use adsb::crc::crc24;
use std::f32::consts::PI;

pub const SAMPLE_RATE: u32 = 2_000_000;
pub const CENTER_HZ: u32 = 868_300_000;

const DECIMATION: usize = 4;
const SPC: usize = 5; // samples per chip at 500 kS/s
const TAPS: usize = 48;
const CUTOFF_HZ: f32 = 110_000.0;

/// Sync word 0x0AF3656C, Manchester encoded (chips in the order of transmission).
const SYNC_OGN: [u8; 8] = [0xAA, 0x66, 0x55, 0xA5, 0x96, 0x99, 0x96, 0x5A];
/// ADS-L: 0xF5724B18 (contains the length byte 24), Manchester encoded.
const SYNC_ADSL: [u8; 8] = [0x55, 0x99, 0x95, 0xA6, 0x9A, 0x65, 0xA9, 0x6A];
const SYNC_CHIPS: usize = 64;
const SYNC_MAX_ERRORS: usize = 4;
const FRAME_CHIPS: usize = SYNC_CHIPS + BITS * 2;
const WINDOW: usize = FRAME_CHIPS * SPC;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Protocol {
    Ogn,
    Adsl,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub protocol: Protocol,
    /// OGN: 26 bytes including FEC; ADS-L: 24 bytes including CRC
    pub data: Vec<u8>,
    /// channel 0 = 868.2 MHz, 1 = 868.4 MHz
    pub channel: u8,
    /// signal strength 0-255
    pub signal: u8,
}

fn lowpass() -> [f32; TAPS] {
    let fc = CUTOFF_HZ / SAMPLE_RATE as f32;
    let mut taps: [f32; TAPS] = std::array::from_fn(|n| {
        let x = n as f32 - (TAPS as f32 - 1.0) / 2.0;
        let sinc = (2.0 * PI * fc * x).sin() / (PI * x);
        let hamming = 0.54 - 0.46 * (2.0 * PI * n as f32 / (TAPS as f32 - 1.0)).cos();
        sinc * hamming
    });
    let sum: f32 = taps.iter().sum();
    for t in &mut taps {
        *t /= sum;
    }
    taps
}

struct Channel {
    number: u8,
    /// Mixing factors; at 2 MS/s, ±100 kHz has a period of 20 samples.
    mixer: [(f32, f32); 20],
    phase: usize,
    history: Vec<(f32, f32)>,
    previous: (f32, f32),
    chip: [f32; SPC],
    chip_pos: usize,
    soft: Vec<f32>,
    level: Vec<f32>,
}

impl Channel {
    fn new(number: u8, offset_hz: f32) -> Self {
        Self {
            number,
            mixer: std::array::from_fn(|n| {
                let a = -2.0 * PI * offset_hz * n as f32 / SAMPLE_RATE as f32;
                (a.cos(), a.sin())
            }),
            phase: 0,
            history: Vec::new(),
            previous: (0.0, 0.0),
            chip: [0.0; SPC],
            chip_pos: 0,
            soft: Vec::new(),
            level: Vec::new(),
        }
    }

    fn filter(&mut self, iq: &[u8], taps: &[f32; TAPS]) {
        for p in iq.chunks_exact(2) {
            let (i, q) = (p[0] as f32 - 127.5, p[1] as f32 - 127.5);
            let (c, s) = self.mixer[self.phase];
            self.phase = (self.phase + 1) % self.mixer.len();
            self.history.push((i * c - q * s, i * s + q * c));
        }
        let mut start = 0;
        while start + TAPS <= self.history.len() {
            let (mut re, mut im) = (0.0, 0.0);
            for (t, v) in taps.iter().zip(&self.history[start..start + TAPS]) {
                re += t * v.0;
                im += t * v.1;
            }
            let (pr, pi) = self.previous;
            let freq = (im * pr - re * pi).atan2(re * pr + im * pi);
            self.previous = (re, im);
            self.chip[self.chip_pos] = freq;
            self.chip_pos = (self.chip_pos + 1) % SPC;
            self.soft.push(self.chip.iter().sum::<f32>() / SPC as f32);
            self.level.push((re * re + im * im).sqrt());
            start += DECIMATION;
        }
        self.history.drain(..start);
    }

    /// Value of chip `k` of a frame starting at `at`.
    fn chip_at(&self, at: usize, k: usize) -> f32 {
        self.soft[at + k * SPC + SPC - 1]
    }

    /// Manchester has no DC component: the mean over the sync word is the frequency error.
    fn sync_mean(&self, at: usize) -> f32 {
        (0..SYNC_CHIPS).map(|k| self.chip_at(at, k)).sum::<f32>() / SYNC_CHIPS as f32
    }

    /// Sync word match: (polarity, quality).
    fn sync_at(&self, at: usize, mean: f32, sync: &[u8; 8]) -> Option<(f32, f32)> {
        let mut errors = 0;
        let mut quality = 0.0;
        for k in 0..SYNC_CHIPS {
            let one = sync[k / 8] & (0x80 >> (k % 8)) != 0;
            let value = self.chip_at(at, k) - mean;
            errors += usize::from((value > 0.0) != one);
            quality += if one { value } else { -value };
            if errors > SYNC_MAX_ERRORS && k + 1 - errors > SYNC_MAX_ERRORS {
                return None; // matches neither normal nor inverted
            }
        }
        if errors <= SYNC_MAX_ERRORS {
            Some((1.0, quality))
        } else if errors >= SYNC_CHIPS - SYNC_MAX_ERRORS {
            Some((-1.0, -quality))
        } else {
            None
        }
    }

    /// ADS-L: hard decision per chip pair, validity is checked with the CRC.
    fn decode_adsl(&self, at: usize, polarity: f32) -> Option<Vec<u8>> {
        let mut data = vec![0u8; adsl::FRAME_BYTES];
        for n in 0..adsl::FRAME_BYTES * 8 {
            let first = self.chip_at(at, SYNC_CHIPS + 2 * n);
            let second = self.chip_at(at, SYNC_CHIPS + 2 * n + 1);
            if (second - first) * polarity > 0.0 {
                data[n / 8] |= 0x80 >> (n % 8);
            }
        }
        (crc24(&data) == 0 && data.iter().any(|&b| b != 0)).then_some(data)
    }

    fn decode_ogn(&self, at: usize, polarity: f32, code: &Ldpc) -> Option<[u8; BYTES]> {
        let mut llr = [0.0f32; BITS];
        for n in 0..BITS {
            // chips "01" = 1, "10" = 0; bytes are sent MSB first.
            let first = self.chip_at(at, SYNC_CHIPS + 2 * n);
            let second = self.chip_at(at, SYNC_CHIPS + 2 * n + 1);
            llr[n / 8 * 8 + 7 - n % 8] = (second - first) * polarity;
        }
        code.decode(&llr)
    }

    fn search(&mut self, code: Option<&Ldpc>, out: &mut Vec<Frame>) {
        let mut at = 0;
        // SPC samples of reserve for the fine search for the best sampling point.
        while at + WINDOW + SPC <= self.soft.len() {
            let mean = self.sync_mean(at);
            let found = [(Protocol::Ogn, &SYNC_OGN), (Protocol::Adsl, &SYNC_ADSL)]
                .into_iter()
                .find(|(_, sync)| self.sync_at(at, mean, sync).is_some());
            let Some((protocol, sync)) = found else {
                at += 1;
                continue;
            };
            let best = (at..at + SPC)
                .filter_map(|p| self.sync_at(p, self.sync_mean(p), sync).map(|s| (p, s)))
                .max_by(|a, b| a.1 .1.total_cmp(&b.1 .1));
            let Some((pos, (polarity, _))) = best else {
                at += 1;
                continue;
            };
            let data = match protocol {
                Protocol::Ogn => code
                    .and_then(|c| self.decode_ogn(pos, polarity, c))
                    .map(|d| d.to_vec()),
                Protocol::Adsl => self.decode_adsl(pos, polarity),
            };
            if let Some(data) = data {
                let length = (SYNC_CHIPS + data.len() * 16) * SPC;
                let level = self.level[pos..pos + length].iter().sum::<f32>() / length as f32;
                out.push(Frame {
                    protocol,
                    data,
                    channel: self.number,
                    signal: (level * 2.0).min(255.0) as u8,
                });
                at = pos + length - SPC;
            } else {
                at += SPC;
            }
        }
        let used = at.min(self.soft.len());
        self.soft.drain(..used);
        self.level.drain(..used);
    }
}

pub struct Demodulator {
    taps: [f32; TAPS],
    channels: [Channel; 2],
    /// without the parity table only ADS-L is decoded
    code: Option<Ldpc>,
}

impl Demodulator {
    pub fn new(code: Option<Ldpc>) -> Self {
        Self {
            taps: lowpass(),
            channels: [Channel::new(0, -100_000.0), Channel::new(1, 100_000.0)],
            code,
        }
    }

    /// Processes an IQ block (2 MS/s, centre 868.3 MHz).
    pub fn process(&mut self, iq: &[u8], out: &mut Vec<Frame>) {
        for ch in &mut self.channels {
            ch.filter(iq, &self.taps);
            ch.search(self.code.as_ref(), out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ldpc::tests::{test_code, test_encode};

    /// Creates synthetic IQ: sync word + Manchester data as 2-FSK ±50 kHz.
    fn modulate(sync: &[u8; 8], frame: &[u8], offset_hz: f32, error_hz: f32) -> Vec<u8> {
        let mut chips: Vec<bool> = (0..SYNC_CHIPS)
            .map(|k| sync[k / 8] & (0x80 >> (k % 8)) != 0)
            .collect();
        for n in 0..frame.len() * 8 {
            let one = frame[n / 8] & (0x80 >> (n % 8)) != 0;
            chips.push(!one);
            chips.push(one);
        }
        let silence = 3000;
        // enough trailing samples, because the search waits for the longer OGN window
        let per_chip = 20;
        let total = silence * 2 + chips.len() * per_chip;
        let mut phase = 0.0f32;
        let mut iq = Vec::with_capacity(total * 2);
        for n in 0..total {
            let chip = n
                .checked_sub(silence)
                .and_then(|m| chips.get(m / per_chip));
            let (amplitude, deviation) = match chip {
                Some(&c) => (80.0, if c { 50_000.0 } else { -50_000.0 }),
                None => (0.0, 0.0),
            };
            phase += 2.0 * PI * (offset_hz + error_hz + deviation) / SAMPLE_RATE as f32;
            phase %= 2.0 * PI;
            iq.push((127.5 + amplitude * phase.cos()).round() as u8);
            iq.push((127.5 + amplitude * phase.sin()).round() as u8);
        }
        iq
    }

    fn roundtrip(offset_hz: f32, error_hz: f32, channel: u8) {
        let code = test_code();
        let mut frame = [0u8; BYTES];
        for (i, b) in frame[..20].iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(37).wrapping_add(11);
        }
        test_encode(&code, &mut frame);
        let iq = modulate(&SYNC_OGN, &frame, offset_hz, error_hz);
        let mut demod = Demodulator::new(Some(code));
        let mut out = Vec::new();
        for block in iq.chunks(4096) {
            demod.process(block, &mut out);
        }
        assert_eq!(out.len(), 1, "Frames: {out:?}");
        assert_eq!((out[0].protocol, out[0].channel), (Protocol::Ogn, channel));
        assert_eq!(out[0].data, frame.to_vec());
    }

    #[test]
    fn decodes_both_channels() {
        roundtrip(-100_000.0, 0.0, 0);
        roundtrip(100_000.0, 0.0, 1);
    }

    #[test]
    fn decodes_adsl_without_ogn_table() {
        let frame = crate::adsl::tests::sample_frame();
        let iq = modulate(&SYNC_ADSL, &frame, -100_000.0, 5_000.0);
        let mut demod = Demodulator::new(None);
        let mut out = Vec::new();
        for block in iq.chunks(4096) {
            demod.process(block, &mut out);
        }
        assert_eq!(out.len(), 1, "Frames: {out:?}");
        assert_eq!((out[0].protocol, out[0].channel), (Protocol::Adsl, 0));
        assert_eq!(out[0].data, frame.to_vec());
    }

    #[test]
    fn tolerates_frequency_error() {
        roundtrip(100_000.0, 20_000.0, 1);
    }
}
