# airtraffic-rx

ADS-B, OGN and ADS-L receiver written in Rust for the Raspberry Pi 5 with two RTL-SDR
dongles (E4000).

| Dongle | Frequency | Content |
|---|---|---|
| 1 | 1090 MHz | ADS-B |
| 2 | 868.3 MHz | OGN + ADS-L |

## Layout

- `crates/sdr-core` – IQ sources (file, RTL-SDR) and configuration
- `crates/adsb` – demodulator, CRC24, message decoding, tracks, outputs
- `crates/ogn` – OGN and ADS-L demodulator and decoders
- `crates/status` – TFT status display, GPS client, network status
- `crates/rx` – the `airtraffic-rx` binary and web server

## Setting up the Pi

Write the SD card with the Raspberry Pi Imager: **Raspberry Pi OS Lite (64-bit)**, with SSH
enabled. Recommended: the 27 W power supply (5 V / 5 A) and the Active Cooler.

```sh
sudo apt update && sudo apt full-upgrade -y
sudo apt install -y build-essential rtl-sdr librtlsdr-dev
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
echo 'blacklist dvb_usb_rtl28xxu' | sudo tee /etc/modprobe.d/blacklist-rtl.conf
sudo reboot
```

Set the serial numbers once. Plug in only **one** dongle at a time and replug it
afterwards:

```sh
rtl_eeprom -d 0 -s ADSB0001   # dongle for 1090 MHz
rtl_eeprom -d 0 -s OGN00001   # dongle for 868 MHz
```

## Build

```sh
cargo test
cargo build --release --features rtlsdr
```

## TFT display and GPS

Enable the Adafruit PiTFT 2.8" (320x240); for the capacitive model use
`pitft28-capacitive`:

```sh
echo 'dtoverlay=pitft28-resistive,rotate=90' | sudo tee -a /boot/firmware/config.txt
sudo reboot
```

`airtraffic-rx run` shows GPS (fix, satellites, position, altitude), reception counters,
the last signal and the network status on it. GPS data comes from `gpsd` (see below). To
test internet access, a TCP connection to 1.1.1.1:443 is opened every 15 s. OGN and ADS-L
are received by the second dongle.

## GPS and time (gpsd + chrony)

`deploy/gpsd.default` contains the device name of a u-blox 6 receiver; change it for a
different GPS (`ls /dev/serial/by-id`).

```sh
sudo apt install -y gpsd gpsd-clients chrony
sudo cp deploy/gpsd.default /etc/default/gpsd
sudo cp deploy/chrony-gps.conf /etc/chrony/conf.d/gps.conf
sudo systemctl enable gpsd
sudo systemctl restart gpsd chrony
```

Check with `cgps` (GPS) and `chronyc sources` (time sources).

## OGN and ADS-L (second dongle)

The parity check table for OGN error correction is not part of this project, because the
reference implementation states no license. It is read at run time from its `ldpc.cpp`:

```sh
curl -o ldpc.cpp https://raw.githubusercontent.com/pjalocha/ogn-tracker/main/src/ldpc.cpp
systemctl --user restart airtraffic-rx
```

Without this file OGN stays disabled; ADS-L does not need it. FLARM is not decoded.

ADS-L follows the EASA specification "ADS-L 4 SRD-860" Issue 2: the traffic payload on the
M-band (868.2 / 868.4 MHz). The O-band (869.525 MHz) and the other payloads are not
received.

## Web map

![Web map with the status column: own station as an antenna, one aircraft, live status](docs/web-map.webp)

Map data in the screenshot: © [OpenStreetMap contributors](https://www.openstreetmap.org/copyright).

`airtraffic-rx run` serves a map on port 8080: `http://airtraffic-rx.local:8080/`.
With a valid certificate it is served over HTTPS instead, see below.
A column to the right of the map shows the status information of the display (below the map
on narrow screens). The button **Network status** switches the column to a second view with
the network status of the Pi and the connected clients: programs connected to the SBS or
Beast port, and browsers that have the web page open. Aircraft with a position appear as symbols, your own station as
an antenna (GPS position, otherwise `station_lat`/`station_lon` from `[web]`).
The browser loads Leaflet (unpkg.com) and map tiles (openstreetmap.org) from the internet.
The server has **no login**: everyone on the local network can also see the station
position. Do not forward the port to the internet.

### Aircraft list

The button **Aircraft list** replaces the map with tables of everything that is currently received, similar to
dump1090, including aircraft without a position. There is one table per protocol, because
they carry different information:

| Table | Besides address, type, altitude, speed, track, vertical rate, position, distance |
|---|---|
| ADS-B | callsign, squawk |
| OGN | address type, standard pressure altitude, turn rate, GPS fix and DOP, relay count |
| ADS-L | address type, flight state, emergency status, accuracy of position and speed, integrity (NIC, SIL, SDA) |

Each table also shows the signal level (dBFS), the number of messages and the age of the
last one. A dash means that the value was not sent. Note that OGN altitude is the GPS
altitude, while ADS-L altitude is measured above the WGS-84 ellipsoid.

The squawk comes from the ADS-B status message or from replies to radar interrogations
(Mode S DF5 and DF21). Such replies cannot be checked on their own, so they are only used for
aircraft that are already known from ADS-B, and a code must be received twice in a row. It
is therefore often shown a while after the aircraft has appeared, or not at all if no radar
is interrogating it.

### HTTPS

Create a self-signed certificate in the project directory on the Pi and restart:

```sh
sh deploy/make-cert.sh
systemctl --user restart airtraffic-rx
```

The script writes `cert.pem` and `key.pem` (valid for 825 days) for the host name and the
current addresses of the Pi. You can use your own certificate instead: replace the two
files, or set `tls_cert` and `tls_key` in `[web]`.

What the program does with it:

| Certificate | Port 8080 (HTTP) | Port 8443 (HTTPS) |
|---|---|---|
| valid | redirects to port 8443 | serves the map |
| missing, unreadable, or key does not match | serves the map with the warning **No valid TLS certificate** | closed |
| expired or not yet valid | serves the map with the warning **No valid TLS certificate** | serves the map; the browser warns |

The files are read at start, so restart after changing them. The validity period is checked
on every request: a certificate that expires while the program runs stops the redirect.
With `https_port = 0` HTTPS is switched off and no warning is shown.

"Valid" means that the files can be loaded, belong together and are within their validity
period. It does not mean that your browser trusts the certificate: with a self-signed one
it warns on the first visit. Compare the SHA-256 fingerprint printed by the script before
you accept it, or import `cert.pem` on your devices as trusted. Never share `key.pem`.

To renew the certificate, or after the address of the Pi has changed, delete both files,
run the script again and restart. HTTPS encrypts the connection but does not add a login.

## Autostart

As a systemd user service, without `sudo` (project in `~/airtraffic-rx`, release built):

```sh
mkdir -p ~/.config/systemd/user
cp deploy/airtraffic-rx.service ~/.config/systemd/user/
loginctl enable-linger        # starts the service at boot, without a login
systemctl --user daemon-reload
systemctl --user enable --now airtraffic-rx
```

Status: `systemctl --user status airtraffic-rx`, log: `journalctl --user -u airtraffic-rx -f`,
after a new build: `systemctl --user restart airtraffic-rx`.

## Running by hand

```sh
cp config.example.toml config.toml   # adjust the serial numbers
sudo install -d -o "$USER" /run/airtraffic-rx   # for aircraft.json, needed after each reboot
RUST_LOG=info ./target/release/airtraffic-rx run --config config.toml
```

## Testing with a recording

```sh
rtl_sdr -f 1090000000 -s 2000000 -g 40 -n 20000000 adsb.iq
./target/release/airtraffic-rx decode-file adsb.iq
```

## Status

- [x] IQ file source, configuration
- [x] ADS-B: demodulation, CRC, callsign decoding
- [x] RTL-SDR hardware source (own FFI bindings to librtlsdr, feature `rtlsdr`)
- [x] ADS-B: CPR position, altitude, velocity, track manager
- [x] Beast (30005), SBS-1 (30003), `aircraft.json` (all untested; tar1090 can connect via Beast or JSON)
- [x] OGN, ADS-L (not yet tested with real transmitters)

Log messages and source code comments are in German.

## License and sources

airtraffic-rx is released under the BSD 3-Clause License ([LICENSE](LICENSE)). Software and
sources used: [THIRD_PARTY.md](THIRD_PARTY.md). The author is
[dk7xe](https://github.com/dk7xe), the main contributor is Claude (Anthropic), see
[AUTHORS.md](AUTHORS.md). Programs built with the `rtlsdr` feature may only be
redistributed under the terms of the GPL because of librtlsdr.
