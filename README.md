# adsl-rx

ADS-B-, OGN- und ADS-L-Empfänger in Rust für Raspberry Pi 3B mit zwei RTL-SDR (E4000).

| Dongle | Frequenz | Inhalt |
|---|---|---|
| 1 | 1090 MHz | ADS-B |
| 2 | 868,3 MHz | OGN + ADS-L |

## Aufbau

- `crates/sdr-core` – IQ-Quellen (Datei, RTL-SDR)  und Konfiguration
- `crates/adsb` – Demodulator, CRC24, Nachrichtendekodierung
- `crates/rx` – Binary `adsl-rx`

## Build (auf dem Pi, 64-bit Raspberry Pi OS)

```sh
sudo apt install build-essential librtlsdr-dev
echo 'blacklist dvb_usb_rtl28xxu' | sudo tee /etc/modprobe.d/blacklist-rtl.conf
rtl_eeprom -d 0 -s ADSB0001   # je Dongle einmalig, Dongle danach neu einstecken
cargo build --release --features rtlsdr
cargo test
```

## Live-Betrieb

```sh
cp config.example.toml config.toml   # Seriennummern anpassen
RUST_LOG=info ./target/release/adsl-rx run --config config.toml
```

## Test mit Aufnahme

```sh
rtl_sdr -f 1090000000 -s 2000000 -g 40 -n 20000000 adsb.iq
./target/release/adsl-rx decode-file adsb.iq
```

## Status

- [x] IQ-Dateiquelle, Config
- [x] ADS-B: Demod, CRC, Callsign-Dekodierung
- [x] RTL-SDR-Hardwarequelle (eigenes FFI auf librtlsdr, Feature `rtlsdr`, ungetestet)
- [x] ADS-B: CPR-Position, Höhe, Geschwindigkeit, Track-Manager
- [x] Beast (30005), SBS-1 (30003), `aircraft.json` (alles ungetestet; tar1090 kann per Beast oder JSON andocken)
- [ ] OGN, ADS-L
