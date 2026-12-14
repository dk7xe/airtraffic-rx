//! LDPC(208,160): Tabelle laden und Fehlerkorrektur (normalisiertes Min-Sum).
//!
//! Die Prüfmatrix ist nicht Teil dieses Projekts. Sie wird aus der Datei
//! `ldpc.cpp` der Referenzimplementierung gelesen.

pub const BITS: usize = 208;
pub const BYTES: usize = BITS / 8;
const CHECKS: usize = 48;
const WORDS: usize = 7;
const ITERATIONS: usize = 32;

pub struct Ldpc {
    /// je Prüfgleichung die beteiligten Codebits
    checks: Vec<Vec<usize>>,
}

impl Ldpc {
    /// `rows[k]`: Prüfgleichung k; Codebit i ist Bit `i % 32` von Wort `i / 32`.
    pub fn new(rows: &[[u32; WORDS]]) -> Self {
        let checks = rows
            .iter()
            .map(|row| {
                (0..BITS)
                    .filter(|&i| row[i / 32] >> (i % 32) & 1 != 0)
                    .collect()
            })
            .collect();
        Self { checks }
    }

    /// Liest `LDPC_ParityCheck_n208k160[48][7]` aus dem Quelltext von `ldpc.cpp`.
    pub fn from_source(text: &str) -> Result<Self, String> {
        let start = text
            .find("LDPC_ParityCheck_n208k160[")
            .ok_or("Tabelle LDPC_ParityCheck_n208k160 nicht gefunden")?;
        let table = &text[start..];
        // Die Referenz schreibt "} ;": deshalb nur nach dem Semikolon suchen.
        let end = table.find(';').ok_or("Tabellenende nicht gefunden")?;

        let words: Vec<u32> = table[..end]
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter_map(|t| t.strip_prefix("0x"))
            .map(|h| u32::from_str_radix(h, 16).map_err(|e| e.to_string()))
            .collect::<Result<_, _>>()?;
        if words.len() != CHECKS * WORDS {
            return Err(format!("{} statt {} Werte", words.len(), CHECKS * WORDS));
        }
        let rows: Vec<[u32; WORDS]> = words
            .chunks_exact(WORDS)
            .map(|c| c.try_into().expect("Länge 7"))
            .collect();
        Ok(Self::new(&rows))
    }

    fn parity_ok(&self, bit: &[bool; BITS]) -> bool {
        self.checks
            .iter()
            .all(|c| c.iter().filter(|&&i| bit[i]).count() % 2 == 0)
    }

    /// Weiche Dekodierung. `llr[i] > 0` bedeutet: Codebit i ist wahrscheinlich 1.
    /// Bit i liegt in Byte `i / 8` an Position `i % 8` (LSB zuerst).
    pub fn decode(&self, llr: &[f32; BITS]) -> Option<[u8; BYTES]> {
        let mut total = *llr;
        let mut messages: Vec<Vec<f32>> =
            self.checks.iter().map(|c| vec![0.0; c.len()]).collect();

        for _ in 0..=ITERATIONS {
            let mut bit = [false; BITS];
            for (b, &v) in bit.iter_mut().zip(total.iter()) {
                *b = v > 0.0;
            }
            if self.parity_ok(&bit) {
                let mut out = [0u8; BYTES];
                for (i, &b) in bit.iter().enumerate() {
                    out[i / 8] |= u8::from(b) << (i % 8);
                }
                // Das Nullwort erfüllt jede Prüfung, ist aber kein Paket.
                return out.iter().any(|&b| b != 0).then_some(out);
            }
            for (check, msg) in self.checks.iter().zip(messages.iter_mut()) {
                // Min-Sum in der Konvention "positiv = 1" (gerade Parität).
                let incoming: Vec<f32> = check
                    .iter()
                    .zip(msg.iter())
                    .map(|(&i, &m)| total[i] - m)
                    .collect();
                for (k, &i) in check.iter().enumerate() {
                    let mut min = f32::MAX;
                    let mut odd_ones = false;
                    for (j, &v) in incoming.iter().enumerate() {
                        if j != k {
                            min = min.min(v.abs());
                            odd_ones ^= v > 0.0;
                        }
                    }
                    let value = if odd_ones { 0.8 * min } else { -0.8 * min };
                    total[i] = incoming[k] + value;
                    msg[k] = value;
                }
            }
        }
        None
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Kleine Ersatzmatrix für Tests: Prüfbit 160+k hängt von einigen Datenbits ab.
    pub(crate) fn test_code() -> Ldpc {
        let mut rows = vec![[0u32; WORDS]; CHECKS];
        for (k, row) in rows.iter_mut().enumerate() {
            for i in [k, k + 48, k + 96, (k * 7 + 3) % 160, 160 + k] {
                row[i / 32] |= 1 << (i % 32);
            }
        }
        Ldpc::new(&rows)
    }

    /// Setzt die 6 Prüfbytes passend zur Ersatzmatrix.
    pub(crate) fn test_encode(code: &Ldpc, frame: &mut [u8; BYTES]) {
        frame[20..].fill(0);
        for (k, check) in code.checks.iter().enumerate() {
            let ones = check
                .iter()
                .filter(|&&i| i < 160 && frame[i / 8] >> (i % 8) & 1 != 0)
                .count();
            if ones % 2 != 0 {
                frame[20 + k / 8] |= 1 << (k % 8);
            }
        }
    }

    fn llr(frame: &[u8; BYTES]) -> [f32; BITS] {
        std::array::from_fn(|i| {
            if frame[i / 8] >> (i % 8) & 1 != 0 {
                1.0
            } else {
                -1.0
            }
        })
    }

    #[test]
    fn corrects_a_weak_wrong_bit() {
        let code = test_code();
        let mut frame = [0u8; BYTES];
        frame[..5].copy_from_slice(b"hallo");
        test_encode(&code, &mut frame);
        let mut soft = llr(&frame);
        soft[3] = -0.1 * soft[3];
        assert_eq!(code.decode(&soft), Some(frame));
    }

    #[test]
    fn rejects_all_zero_word() {
        assert_eq!(test_code().decode(&[-1.0; BITS]), None);
    }

    /// Gegenprobe mit der echten Referenzdatei: Kodieren mit deren Generatormatrix,
    /// prüfen mit unserem Decoder. `cargo test -p ogn -- --ignored`
    #[test]
    #[ignore = "benoetigt ../../ldpc.cpp"]
    fn matches_reference_generator() {
        let text = std::fs::read_to_string("../../ldpc.cpp").unwrap();
        let code = Ldpc::from_source(&text).unwrap();

        let table = &text[text.find("LDPC_ParityGen_n208k160[").unwrap()..];
        let gen: Vec<u32> = table[..table.find(';').unwrap()]
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter_map(|t| t.strip_prefix("0x"))
            .map(|h| u32::from_str_radix(h, 16).unwrap())
            .collect();
        assert_eq!(gen.len(), CHECKS * 5);

        for seed in 1..50u8 {
            let mut frame = [0u8; BYTES];
            for (i, b) in frame[..20].iter_mut().enumerate() {
                *b = (i as u8).wrapping_mul(seed).wrapping_add(seed ^ 0x5A);
            }
            for (k, row) in gen.chunks_exact(5).enumerate() {
                let ones: u32 = row
                    .iter()
                    .enumerate()
                    .map(|(w, &g)| {
                        let word = u32::from_le_bytes(frame[4 * w..4 * w + 4].try_into().unwrap());
                        (word & g).count_ones()
                    })
                    .sum();
                if ones % 2 != 0 {
                    frame[20 + k / 8] |= 1 << (k % 8);
                }
            }
            assert_eq!(code.decode(&llr(&frame)), Some(frame), "seed {seed}");

            // Drei schwach falsche Bits muessen korrigiert werden.
            let mut soft = llr(&frame);
            for i in [3, 77, 190] {
                soft[i] *= -0.2;
            }
            assert_eq!(code.decode(&soft), Some(frame), "Korrektur, seed {seed}");
        }
    }

    #[test]
    fn parses_table_source() {
        let mut text = String::from("static const uint32_t LDPC_ParityCheck_n208k160[48][7]\n= {\n");
        for _ in 0..CHECKS {
            text.push_str(" { 0x00000003, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000 },\n");
        }
        text.push_str("} ;\n");
        let code = Ldpc::from_source(&text).unwrap();
        assert_eq!(code.checks.len(), CHECKS);
        assert_eq!(code.checks[0], vec![0, 1]);
    }
}
