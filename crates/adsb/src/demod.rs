//! PPM-Demodulator für 1090 MHz bei 2 MS/s (2 Samples pro Bit).
//!
//! Eingabe: 8-Bit-IQ (interleaved). Ausgabe: CRC-gültige DF17/DF18-Frames und die
//! Squawks aus Radar-Antworten (DF5/DF21) bereits bekannter Flugzeuge.

use crate::crc::crc24;
use crate::decode::squawk;
use std::collections::HashSet;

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

/// Squawk aus einer Identity-Antwort. Diese tragen keine prüfbare CRC: die Adresse
/// steckt in der Prüfsumme, gültig ist eine Antwort daher nur für bekannte Adressen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Identity {
    pub icao: u32,
    pub squawk: u16,
}

pub struct Demodulator {
    /// Adressen, für die Identity-Antworten angenommen werden
    pub known: HashSet<u32>,
    /// Gefundene Identity-Antworten; der Aufrufer leert die Liste
    pub identities: Vec<Identity>,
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
            known: HashSet::new(),
            identities: Vec::new(),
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
            } else if let Some((identity, length)) = try_identity(&self.mags[i..i + WINDOW], &self.known) {
                self.identities.push(identity);
                i += length;
            } else {
                i += 1;
            }
        }
        self.mags.drain(..i);
        self.consumed += i as u64;
    }
}

fn has_preamble(w: &[u16]) -> bool {
    let high_min = HIGH.iter().map(|&k| w[k]).min().unwrap_or(0);
    let low_max = LOW.iter().map(|&k| w[k]).max().unwrap_or(0);
    high_min > low_max
}

fn bit(w: &[u16], k: usize) -> bool {
    w[PREAMBLE + 2 * k] > w[PREAMBLE + 2 * k + 1]
}

/// DF5 (56 Bit) oder DF21 (112 Bit); liefert auch die Länge in Samples.
fn try_identity(w: &[u16], known: &HashSet<u32>) -> Option<(Identity, usize)> {
    if known.is_empty() || !has_preamble(w) {
        return None;
    }
    let df = (0..5).fold(0u8, |df, k| df << 1 | bit(w, k) as u8);
    let bytes = match df {
        5 => 7,
        21 => 14,
        _ => return None,
    };
    let mut data = [0u8; 14];
    for k in 0..bytes * 8 {
        if bit(w, k) {
            data[k / 8] |= 0x80 >> (k % 8);
        }
    }
    let parity = data[bytes - 3..bytes].iter().fold(0u32, |p, &b| p << 8 | b as u32);
    let icao = crc24(&data[..bytes - 3]) ^ parity;
    known.contains(&icao).then(|| {
        let identity = Identity {
            icao,
            squawk: squawk(data[2], data[3]),
        };
        (identity, PREAMBLE + 16 * bytes)
    })
}

fn try_frame(w: &[u16]) -> Option<([u8; 14], u8)> {
    if !has_preamble(w) {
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
        for k in 0..frame.len() * 8 {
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
    fn takes_squawk_only_from_known_aircraft() {
        // DF5 mit Squawk 0356, die Adresse 0x3C6444 in die Prüfsumme gerechnet
        let mut frame = [0x28, 0x00, 0x11, 0x6D, 0, 0, 0];
        let ap = crc24(&frame[..4]) ^ 0x3C6444;
        frame[4..].copy_from_slice(&ap.to_be_bytes()[1..]);
        let iq = modulate(&frame);

        let mut d = Demodulator::new();
        let mut out = Vec::new();
        d.process(&iq, &mut out);
        assert!(d.identities.is_empty() && out.is_empty());

        let mut d = Demodulator::new();
        d.known.insert(0x3C6444);
        d.process(&iq, &mut out);
        assert_eq!(
            d.identities,
            [Identity {
                icao: 0x3C6444,
                squawk: 0o356
            }]
        );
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
