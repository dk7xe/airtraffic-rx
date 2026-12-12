# adsl-rx

ADS-B-, OGN- und ADS-L-Empfänger in Rust für Raspberry Pi 3B mit zwei RTL-SDR (E4000).

| Dongle | Frequenz | Inhalt |
|---|---|---|
| 1 | 1090 MHz | ADS-B |
| 2 | 868,3 MHz | OGN + ADS-L |

## Aufbau

- `crates/sdr-core` – IQ-Quellen (Datei; Dongle folgt) und Konfiguration
- `crates/adsb` – Demodulator, CRC24, Nachrichtendekodierung
- `crates/rx` – Binary `adsl-rx`

## Build (auf dem Pi, 64-bit Raspberry Pi OS)

```sh
cargo build --release
cargo test
```

## Test mit Aufnahme

```sh
rtl_sdr -f 1090000000 -s 2000000 -g 40 -n 20000000 adsb.iq
./target/release/adsl-rx decode-file adsb.iq
```

## Status

- [x] IQ-Dateiquelle, Config
- [x] ADS-B: Demod, CRC, Callsign-Dekodierung
- [ ] RTL-SDR-Hardwarequelle
- [ ] ADS-B: CPR-Position, Höhe, Geschwindigkeit, Track-Manager
- [ ] Beast/SBS-Ausgabe
- [ ] OGN, ADS-L
