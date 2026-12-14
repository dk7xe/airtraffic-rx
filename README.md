# airtraffic-rx

ADS-B-, OGN- und ADS-L-Empfänger in Rust für Raspberry Pi 5 mit zwei RTL-SDR (E4000).

| Dongle | Frequenz | Inhalt |
|---|---|---|
| 1 | 1090 MHz | ADS-B |
| 2 | 868,3 MHz | OGN + ADS-L |

## Aufbau

- `crates/sdr-core` – IQ-Quellen (Datei, RTL-SDR)  und Konfiguration
- `crates/adsb` – Demodulator, CRC24, Nachrichtendekodierung
- `crates/rx` – Binary `airtraffic-rx`

## Einrichtung des Pi

SD-Karte mit dem Raspberry Pi Imager beschreiben: **Raspberry Pi OS Lite (64-bit)**,
SSH aktivieren. Empfohlen: 27-W-Netzteil (5 V / 5 A) und Active Cooler.

```sh
sudo apt update && sudo apt full-upgrade -y
sudo apt install -y build-essential rtl-sdr librtlsdr-dev
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
echo 'blacklist dvb_usb_rtl28xxu' | sudo tee /etc/modprobe.d/blacklist-rtl.conf
sudo reboot
```

Seriennummern einmalig setzen, dabei immer nur **einen** Dongle einstecken
und ihn danach neu einstecken:

```sh
rtl_eeprom -d 0 -s ADSB0001   # Dongle für 1090 MHz
rtl_eeprom -d 0 -s OGN00001   # Dongle für 868 MHz
```

## Build

```sh
cargo test
cargo build --release --features rtlsdr
```

## TFT-Display und GPS

Adafruit PiTFT 2.8" (320x240) aktivieren (kapazitive Variante: `pitft28-capacitive`):

```sh
echo 'dtoverlay=pitft28-resistive,rotate=90' | sudo tee -a /boot/firmware/config.txt
sudo reboot
```

`airtraffic-rx run` zeigt darauf GPS (Fix, Satelliten, Position, Höhe), Empfangszähler,
das letzte Signal und den Netzwerkstatus. Die GPS-Daten kommen von `gpsd` (siehe unten). Für den Internet-Test wird alle 15 s eine TCP-Verbindung
zu 1.1.1.1:443 aufgebaut. OGN und ADS-L empfängt der zweite Dongle.

## GPS und Uhrzeit (gpsd + chrony)

In `deploy/gpsd.default` steht der Gerätename des u-blox 6; bei anderem GPS anpassen
(`ls /dev/serial/by-id`).

```sh
sudo apt install -y gpsd gpsd-clients chrony
sudo cp deploy/gpsd.default /etc/default/gpsd
sudo cp deploy/chrony-gps.conf /etc/chrony/conf.d/gps.conf
sudo systemctl enable gpsd
sudo systemctl restart gpsd chrony
```

Prüfen: `cgps` (GPS), `chronyc sources` (Zeitquellen).

## OGN (zweiter Dongle)

Die Prüftabelle der Fehlerkorrektur ist nicht Teil dieses Projekts, denn die Referenz
hat keine Lizenzangabe. Sie wird zur Laufzeit aus deren `ldpc.cpp` gelesen:

```sh
curl -o ldpc.cpp https://raw.githubusercontent.com/pjalocha/ogn-tracker/main/src/ldpc.cpp
systemctl --user restart airtraffic-rx
```

Ohne die Datei bleibt OGN abgeschaltet; ADS-L braucht sie nicht. FLARM wird nicht dekodiert.
ADS-L folgt der EASA-Spezifikation "ADS-L 4 SRD-860" Issue 2: Traffic-Payload auf dem M-Band
(868,2 / 868,4 MHz). O-Band (869,525 MHz) und die übrigen Payloads werden nicht empfangen.

## Karte im Browser

`airtraffic-rx run` startet auf Port 8080 eine Karte: `http://airtraffic-rx.local:8080/`.
Rechts neben der Karte stehen dieselben Statusangaben wie auf dem Display (auf schmalen
Bildschirmen darunter).
Flugzeuge mit Position erscheinen als Symbole, die eigene Station als Antenne
(GPS-Position, sonst `station_lat`/`station_lon` aus `[web]`).
Der Browser lädt Leaflet (unpkg.com) und Kartenkacheln (openstreetmap.org) aus dem Internet.
Der Server hat **keine Anmeldung**: jeder im lokalen Netz sieht auch die Stationsposition.
Den Port nicht ins Internet weiterleiten.

## Autostart

Als systemd-Benutzerdienst, ohne `sudo` (Projekt liegt in `~/airtraffic-rx`, Release ist gebaut):

```sh
mkdir -p ~/.config/systemd/user
cp deploy/airtraffic-rx.service ~/.config/systemd/user/
loginctl enable-linger        # startet den Dienst beim Booten, ohne Anmeldung
systemctl --user daemon-reload
systemctl --user enable --now airtraffic-rx
```

Status: `systemctl --user status airtraffic-rx`, Protokoll: `journalctl --user -u airtraffic-rx -f`,
nach einem neuen Build: `systemctl --user restart airtraffic-rx`.

## Live-Betrieb

```sh
cp config.example.toml config.toml   # Seriennummern anpassen
sudo install -d -o "$USER" /run/airtraffic-rx   # für aircraft.json, nach jedem Neustart nötig
RUST_LOG=info ./target/release/airtraffic-rx run --config config.toml
```

## Test mit Aufnahme

```sh
rtl_sdr -f 1090000000 -s 2000000 -g 40 -n 20000000 adsb.iq
./target/release/airtraffic-rx decode-file adsb.iq
```

## Status

- [x] IQ-Dateiquelle, Config
- [x] ADS-B: Demod, CRC, Callsign-Dekodierung
- [x] RTL-SDR-Hardwarequelle (eigenes FFI auf librtlsdr, Feature `rtlsdr`)
- [x] ADS-B: CPR-Position, Höhe, Geschwindigkeit, Track-Manager
- [x] Beast (30005), SBS-1 (30003), `aircraft.json` (alles ungetestet; tar1090 kann per Beast oder JSON andocken)
- [x] OGN, ADS-L (noch ohne Test mit echten Sendern)

## Quellen und Lizenzen

airtraffic-rx steht unter der BSD-3-Clause-Lizenz ([LICENSE](LICENSE)). Verwendete Software und
Quellen: [QUELLEN.md](QUELLEN.md). Autor ist [dk7xe](https://github.com/dk7xe),
Hauptmitwirkender Claude (Anthropic), siehe
[AUTHORS.md](AUTHORS.md). Mit dem Feature `rtlsdr` gebaute Programme dürfen wegen
librtlsdr nur unter Einhaltung der GPL weitergegeben werden.
