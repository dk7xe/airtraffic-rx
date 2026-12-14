//! FSK-Demodulator für beide OGN-Kanäle aus einem 2-MS/s-Strom um 868,3 MHz.
//!
//! Je Kanal: auf 0 Hz mischen, Tiefpass, auf 500 kS/s dezimieren, FM-Diskriminator,
//! Mittelung über einen Chip (5 Samples), Syncwort-Suche, Manchester, LDPC.

use crate::ldpc::{Ldpc, BITS, BYTES};
use std::f32::consts::PI;

pub const SAMPLE_RATE: u32 = 2_000_000;
pub const CENTER_HZ: u32 = 868_300_000;

const DECIMATION: usize = 4;
const SPC: usize = 5; // Samples je Chip bei 500 kS/s
const TAPS: usize = 48;
const CUTOFF_HZ: f32 = 110_000.0;

/// Syncwort 0x0AF3656C, Manchester-kodiert (Chips in Sendereihenfolge).
const SYNC: [u8; 8] = [0xAA, 0x66, 0x55, 0xA5, 0x96, 0x99, 0x96, 0x5A];
const SYNC_CHIPS: usize = 64;
const SYNC_MAX_ERRORS: usize = 4;
const FRAME_CHIPS: usize = SYNC_CHIPS + BITS * 2;
const WINDOW: usize = FRAME_CHIPS * SPC;

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub data: [u8; BYTES],
    /// Kanal 0 = 868,2 MHz, 1 = 868,4 MHz
    pub channel: u8,
    /// Signalstärke 0-255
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
    /// Mischfaktoren; ±100 kHz haben bei 2 MS/s eine Periode von 20 Samples.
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

    /// Chipwert `k` eines bei `at` beginnenden Frames.
    fn chip_at(&self, at: usize, k: usize) -> f32 {
        self.soft[at + k * SPC + SPC - 1]
    }

    /// Syncwort-Treffer: (Schwelle, Polarität, Güte).
    fn sync_at(&self, at: usize) -> Option<(f32, f32, f32)> {
        // Manchester ist gleichanteilfrei: der Mittelwert ist der Frequenzfehler.
        let mean = (0..SYNC_CHIPS).map(|k| self.chip_at(at, k)).sum::<f32>() / SYNC_CHIPS as f32;
        let mut errors = 0;
        let mut quality = 0.0;
        for k in 0..SYNC_CHIPS {
            let one = SYNC[k / 8] & (0x80 >> (k % 8)) != 0;
            let value = self.chip_at(at, k) - mean;
            errors += usize::from((value > 0.0) != one);
            quality += if one { value } else { -value };
        }
        if errors <= SYNC_MAX_ERRORS {
            Some((mean, 1.0, quality))
        } else if errors >= SYNC_CHIPS - SYNC_MAX_ERRORS {
            Some((mean, -1.0, -quality))
        } else {
            None
        }
    }

    fn decode_at(&self, at: usize, polarity: f32, code: &Ldpc) -> Option<[u8; BYTES]> {
        let mut llr = [0.0f32; BITS];
        for n in 0..BITS {
            // Chips "01" = 1, "10" = 0; Bytes werden MSB zuerst gesendet.
            let first = self.chip_at(at, SYNC_CHIPS + 2 * n);
            let second = self.chip_at(at, SYNC_CHIPS + 2 * n + 1);
            llr[n / 8 * 8 + 7 - n % 8] = (second - first) * polarity;
        }
        code.decode(&llr)
    }

    fn search(&mut self, code: &Ldpc, out: &mut Vec<Frame>) {
        let mut at = 0;
        // SPC Samples Reserve für die Feinsuche nach dem besten Abtastpunkt.
        while at + WINDOW + SPC <= self.soft.len() {
            if self.sync_at(at).is_none() {
                at += 1;
                continue;
            }
            let best = (at..at + SPC)
                .filter_map(|p| self.sync_at(p).map(|s| (p, s)))
                .max_by(|a, b| a.1 .2.total_cmp(&b.1 .2));
            let Some((pos, (_, polarity, _))) = best else {
                at += 1;
                continue;
            };
            if let Some(data) = self.decode_at(pos, polarity, code) {
                let level = self.level[pos..pos + WINDOW].iter().sum::<f32>() / WINDOW as f32;
                out.push(Frame {
                    data,
                    channel: self.number,
                    signal: (level * 2.0).min(255.0) as u8,
                });
                at = pos + WINDOW - SPC;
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
    code: Ldpc,
}

impl Demodulator {
    pub fn new(code: Ldpc) -> Self {
        Self {
            taps: lowpass(),
            channels: [Channel::new(0, -100_000.0), Channel::new(1, 100_000.0)],
            code,
        }
    }

    /// Verarbeitet einen IQ-Block (2 MS/s, Mitte 868,3 MHz).
    pub fn process(&mut self, iq: &[u8], out: &mut Vec<Frame>) {
        for ch in &mut self.channels {
            ch.filter(iq, &self.taps);
            ch.search(&self.code, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ldpc::tests::{test_code, test_encode};

    /// Erzeugt synthetisches IQ: Syncwort + Manchester-Daten als 2-FSK ±50 kHz.
    fn modulate(frame: &[u8; BYTES], offset_hz: f32, error_hz: f32) -> Vec<u8> {
        let mut chips: Vec<bool> = (0..SYNC_CHIPS)
            .map(|k| SYNC[k / 8] & (0x80 >> (k % 8)) != 0)
            .collect();
        for n in 0..BITS {
            let one = frame[n / 8] & (0x80 >> (n % 8)) != 0;
            chips.push(!one);
            chips.push(one);
        }
        let silence = 3000;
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
        let iq = modulate(&frame, offset_hz, error_hz);
        let mut demod = Demodulator::new(code);
        let mut out = Vec::new();
        for block in iq.chunks(4096) {
            demod.process(block, &mut out);
        }
        assert_eq!(out.len(), 1, "Frames: {out:?}");
        assert_eq!((out[0].data, out[0].channel), (frame, channel));
    }

    #[test]
    fn decodes_both_channels() {
        roundtrip(-100_000.0, 0.0, 0);
        roundtrip(100_000.0, 0.0, 1);
    }

    #[test]
    fn tolerates_frequency_error() {
        roundtrip(100_000.0, 20_000.0, 1);
    }
}
