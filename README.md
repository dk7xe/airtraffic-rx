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

## Prerequisites

### Hardware

| Part | Needed for | Remark |
|---|---|---|
| Raspberry Pi 5 | everything | tested with a Pi 5 Model B |
| microSD card, 16 GB or more | operating system and build | |
| Power supply 27 W (5 V / 5 A) | stable operation | weaker supplies cause undervoltage with the dongles |
| Active Cooler | stable operation | recommended |
| RTL-SDR dongle with antenna for 1090 MHz | ADS-B | tested with Nooelec, E4000 tuner |
| second RTL-SDR dongle with antenna for 868 MHz | OGN and ADS-L | optional: without it remove `[ogn]` from the configuration |
| USB GPS receiver | position and time | optional, tested with u-blox 6; else set `station_lat`/`station_lon` |
| Adafruit PiTFT 2.8" (320x240) | status display | optional: without it set `display = false` |

A network connection (LAN or WLAN) is needed, with internet access for the installation
and for the map tiles in the browser.

### Software

| Software | Needed for |
|---|---|
| Raspberry Pi OS Lite (64-bit), based on Debian 13 "trixie" | operating system |
| Rust, current stable release with Cargo (tested with 1.100) | building |
| `build-essential` | C compiler and linker for some of the Rust dependencies |
| `librtlsdr-dev` | access to the dongles (feature `rtlsdr`) |
| `rtl-sdr` | `rtl_eeprom`, `rtl_test`, `rtl_sdr` and the permissions for the dongles |
| `git`, `curl` | downloading the source code, Rust and the OGN table |
| `openssl` | creating the certificate for HTTPS |
| `gpsd`, `gpsd-clients`, `chrony` | GPS and time, only with a GPS receiver |

## Installation

Write the SD card with the Raspberry Pi Imager: **Raspberry Pi OS Lite (64-bit)**. In the
settings of the Imager set a user, enable SSH, configure the network and, if you like, use
`airtraffic-rx` as host name. Then log in with SSH and install the packages:

```sh
sudo apt update && sudo apt full-upgrade -y
sudo apt install -y build-essential git curl openssl rtl-sdr librtlsdr-dev
```

Install Rust with [rustup](https://rustup.rs), for your user and without `sudo` (accept the
default installation):

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
. "$HOME/.cargo/env"
cargo --version
```

Stop the DVB-T driver of the kernel from claiming the dongles, and restart:

```sh
echo 'blacklist dvb_usb_rtl28xxu' | sudo tee /etc/modprobe.d/blacklist-rtl.conf
sudo reboot
```

Download the source code into your home directory:

```sh
git clone https://github.com/dk7xe/airtraffic-rx.git ~/airtraffic-rx
cd ~/airtraffic-rx
```

All following commands are run in this directory. Later updates: `git pull`, build again
and restart the service.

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
cp config.example.toml config.toml   # then adjust it, e.g. the serial numbers
```

The first build takes a few minutes.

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
Looking at the pages needs **no login**: everyone on the local network can also see the
station position. Only changing the [settings](#settings) needs a password. Do not forward
the port to the internet.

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

### Settings

The button **Settings** opens a page for:

| Group | Settings |
|---|---|
| Proximity warning | on/off, radius, height, ignored addresses |
| Station position | GPS or a fixed position (latitude, longitude, altitude) |
| Reception | gain and frequency correction (ppm) of both dongles, OGN/ADS-L on/off |
| Display | units, TFT status display on/off, airspaces on/off |

Changes need a password and are only accepted over [HTTPS](#https). Set the password once
on the Pi, in the project directory (at least 8 characters, the input is not shown):

```sh
./target/release/airtraffic-rx set-password
```

The page never writes `config.toml`. It stores its values in `settings.json` next to it,
and these override the configuration file; delete `settings.json` to go back. The password
is stored as a salted hash in `password.hash`. After five wrong passwords further attempts
are refused for a minute. Changes of reception or display restart the program (under
systemd it comes back by itself); all other changes apply at once.

**Units** switches the web page and the TFT display between metric (km, m, km/h) and
nautical (NM, ft, kt). The SBS and Beast outputs are not affected.

### Proximity warning

The web page shows a popup when an aircraft comes within the set radius of the station and
is not higher above it than the set height (lower aircraft always count), once for every aircraft per browser tab. Defaults:
5 km and 500 m. If the aircraft or the station has no altitude, the radius alone decides.
Addresses in the list of ignored addresses (6 hex digits, for example your own tracker)
never cause a warning. The popup only appears while the page is open. It is an
information for the ground station, **not a collision warning system**.

### Airspaces

The setting **Show airspaces** switches the airspaces on the map on or off for everybody.
While it is on, the box **Airspaces** on the map hides them in the own browser; a click on an
area shows its name, class and limits. The data is not part of this project: put a file in
[OpenAir format](http://www.winpilot.com/UsersGuide/UserAirspace.asp) as `airspace.txt`
next to `config.toml`. For Germany the DAeC publishes one free of charge:
[Luftraumdaten](https://www.daec.de/fachbereiche/luftraum-flugsicherheit-betrieb/luftraumdaten/).
Check its terms of use, and replace the file when a new one is published. Do not use the
map for navigation.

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
RUST_LOG=info ./target/release/airtraffic-rx run --config config.toml
```

Stop the service first if it is running. If you set `json_dir` for `aircraft.json`, the
directory must exist; below `/run` it has to be created again after each reboot, e.g. with
`sudo install -d -o "$USER" /run/airtraffic-rx`.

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
- [x] SBS-1 (30003), tested with QGroundControl
- [x] Beast (30005) and `aircraft.json` for tar1090 and similar programs (not yet tested)
- [x] OGN and ADS-L, tested with SoftRF on a LilyGO T-Echo

## License and sources

airtraffic-rx is released under the BSD 3-Clause License ([LICENSE](LICENSE)). Software and
sources used: [THIRD_PARTY.md](THIRD_PARTY.md). The author is
[dk7xe](https://github.com/dk7xe), the main contributor is Claude (Anthropic), see
[AUTHORS.md](AUTHORS.md). Programs built with the `rtlsdr` feature may only be
redistributed under the terms of the GPL because of librtlsdr.
