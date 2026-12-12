//! PPM-Demodulator für 1090 MHz bei 2 MS/s (2 Samples pro Bit).
//!
//! Eingabe: 8-Bit-IQ (interleaved). Ausgabe: CRC-gültige DF17/DF18-Frames.

use crate::crc::crc24;

const PREAMBLE: usize = 16; // 8 µs
const BITS: usize = 112;
const WINDOW: usize = PREAMBLE + 2 * BITS; // 240 Samples

/// Samples der vier Preamble-Pulse (0, 1, 3.5, 4.5 µs) und der Lücken dazwischen.
const HIGH: [usize; 4] = [0, 2, 7, 9];
const LOW: [usize; 6] = [1, 3, 4, 5, 6, 8];

#[derive(Debug, Clone, PartialEq)]
pub struct RawFrame {
    pub data: [u8; 14],
    /// Sample-Position (Zähler seit Start) – Basis für späteren MLAT-Zeitstempel.
    pub sample_pos: u64,
    /// Mittlere Pulsstärke der Preamble (0-255), für das Beast-Signalbyte.
    pub signal: u8,
}

pub struct Demodulator {
    lut: Vec<u16>,
    mags: Vec<u16>,
    consumed: u64,
}

impl Default for Demodulator {
    fn default() -> Self {
        Self::new()
    }
}

impl Demodulator {
    pub fn new() -> Self {
        let mut lut = vec![0u16; 65536];
        for i in 0..256usize {
            for q in 0..256usize {
                let di = i as f32 - 127.5;
                let dq = q as f32 - 127.5;
                lut[(i << 8) | q] = ((di * di + dq * dq).sqrt() * 360.0) as u16;
            }
        }
        Self {
            lut,
            mags: Vec::new(),
            consumed: 0,
        }
    }

    /// Verarbeitet einen IQ-Block (gerade Byteanzahl). Gefundene Frames werden an `out` angehängt.
    pub fn process(&mut self, iq: &[u8], out: &mut Vec<RawFrame>) {
        for p in iq.chunks_exact(2) {
            let idx = ((p[0] as usize) << 8) | (p[1] as usize);
            self.mags.push(self.lut[idx]);
        }

        let n = self.mags.len();
        let mut i = 0;
        while i + WINDOW <= n {
            if let Some((data, signal)) = try_frame(&self.mags[i..i + WINDOW]) {
                out.push(RawFrame {
                    data,
                    sample_pos: self.consumed + i as u64,
                    signal,
                });
                i += WINDOW;
            } else {
                i += 1;
            }
        }
        self.mags.drain(..i);
        self.consumed += i as u64;
    }
}

fn try_frame(w: &[u16]) -> Option<([u8; 14], u8)> {
    let high_min = HIGH.iter().map(|&k| w[k]).min()?;
    let low_max = LOW.iter().map(|&k| w[k]).max()?;
    if high_min <= low_max {
        return None;
    }

    let mut data = [0u8; 14];
    for k in 0..BITS {
        let a = w[PREAMBLE + 2 * k];
        let b = w[PREAMBLE + 2 * k + 1];
        if a > b {
            data[k / 8] |= 0x80 >> (k % 8);
        }
        if k == 4 {
            let df = data[0] >> 3;
            if df != 17 && df != 18 {
                return None;
            }
        }
    }
    if crc24(&data) == 0 {
        let sum: u32 = HIGH.iter().map(|&k| w[k] as u32).sum();
        let signal = ((sum / 4) >> 8).min(255) as u8;
        Some((data, signal))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::from_hex;

    /// Erzeugt synthetisches IQ für einen Frame (inkl. Stille davor/danach).
    fn modulate(frame: &[u8]) -> Vec<u8> {
        let mut s = vec![false; WINDOW];
        for &k in &HIGH {
            s[k] = true;
        }
        for k in 0..BITS {
            let bit = frame[k / 8] & (0x80 >> (k % 8)) != 0;
            s[PREAMBLE + 2 * k] = bit;
            s[PREAMBLE + 2 * k + 1] = !bit;
        }
        let mut samples = vec![false; 50];
        samples.extend(s);
        samples.extend(vec![false; 50]);
        samples
            .iter()
            .flat_map(|&h| if h { [227u8, 127] } else { [127u8, 127] })
            .collect()
    }

    #[test]
    fn finds_frame_in_synthetic_signal() {
        let frame = from_hex("8D4840D6202CC371C32CE0576098");
        let iq = modulate(&frame);
        let mut d = Demodulator::new();
        let mut out = Vec::new();
        d.process(&iq, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(&out[0].data[..], &frame[..]);
        assert_eq!(out[0].sample_pos, 50);
    }

    #[test]
    fn works_across_block_boundaries() {
        let frame = from_hex("8D4840D6202CC371C32CE0576098");
        let iq = modulate(&frame);
        let mut d = Demodulator::new();
        let mut out = Vec::new();
        for chunk in iq.chunks(200) {
            d.process(chunk, &mut out);
        }
        assert_eq!(out.len(), 1);
    }
}
