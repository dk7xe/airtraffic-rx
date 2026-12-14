# Software-Quellen und Lizenzen

Stand: 2026-12-14. Der Quelltext von airtraffic-rx steht unter der BSD-3-Clause-Lizenz, siehe
[LICENSE](LICENSE). Fremde Quelltexte sind nicht in diesem Repository enthalten.

## Systembibliotheken (auf dem Pi installiert, dynamisch gelinkt)

| Software | Lizenz | Quelle |
|---|---|---|
| librtlsdr (Osmocom rtl-sdr) | GPL-2.0-or-later | https://gitea.osmocom.org/sdr/rtl-sdr |
| libusb-1.0 (von librtlsdr genutzt) | LGPL-2.1-or-later | https://github.com/libusb/libusb |

**Wichtig für fertige Programme:** Mit dem Feature `rtlsdr` wird gegen librtlsdr (GPL)
gelinkt. Wer ein so gebautes Programm weitergibt (Binärdatei, SD-Karten-Image), muss
dafür die Bedingungen der GPL einhalten, unabhängig von der Lizenz dieses Quelltexts.

## Dienste (eigenständige Programme, nur über Schnittstellen genutzt)

| Software | Lizenz | Quelle |
|---|---|---|
| gpsd (JSON über TCP) | BSD-2-Clause | https://gpsd.io |
| chrony (Zeit aus gpsd) | GPL-2.0 | https://chrony-project.org |

## Webkarte (lädt der Browser zur Laufzeit)

| Software / Daten | Lizenz | Quelle |
|---|---|---|
| Leaflet 1.9.4 | BSD-2-Clause | https://leafletjs.com (über unpkg.com) |
| Kartendaten OpenStreetMap | ODbL 1.0, Namensnennung auf der Karte | https://www.openstreetmap.org/copyright |

Für die Kacheln von tile.openstreetmap.org gilt zusätzlich die Nutzungsrichtlinie:
https://operations.osmfoundation.org/policies/tiles/

## Protokolle und Referenzen

- **Mode S / ADS-B:** eigene Implementierung nach den öffentlich beschriebenen Verfahren
  (CRC, CPR). Testwerte nach Junzi Sun, "The 1090MHz Riddle", https://mode-s.org
- **ADS-L:** eigene Implementierung nach EASA "ADS-L 4 SRD-860", Issue 2
  (https://www.easa.europa.eu). Die Spezifikation liegt nicht im Repository.
- **OGN-Tracker:** eigener Code; die Protokollangaben (Funkparameter, Rahmenaufbau,
  Feldkodierung) stammen aus https://github.com/pjalocha/ogn-tracker von Pawel Jalocha.
  Dort wurde keine Lizenzdatei gefunden. Deshalb ist nichts daraus übernommen; die
  LDPC-Prüftabelle (`ldpc.cpp`) lädt jeder Nutzer selbst, sie wird erst zur Laufzeit
  gelesen und darf nicht mit eingecheckt werden.

## Schriften

Die Display-Schriften kommen aus `embedded-graphics` und gehen auf die gemeinfreien
X11-Schriften "misc-fixed" zurück.

## Rust-Crates (über Cargo geladen)

`*` = direkte Abhängigkeit. Die vollständigen Lizenztexte liegen den Crates bei.

| Crate | Version | Lizenz (SPDX) | Quelle |
|---|---|---|---|
| aho-corasick | 1.1.5 | Unlicense OR MIT | https://github.com/BurntSushi/aho-corasick |
| anstream | 1.0.1 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| anstyle | 1.0.15 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| anstyle-parse | 1.0.1 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| anstyle-query | 1.1.6 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| anyhow * | 1.0.105 | MIT OR Apache-2.0 | https://github.com/dtolnay/anyhow |
| autocfg | 1.5.2 | Apache-2.0 OR MIT | https://github.com/cuviper/autocfg |
| az | 1.2.1 | MIT OR Apache-2.0 | https://gitlab.com/tspiteri/az |
| byteorder | 1.5.1 | Unlicense OR MIT | https://github.com/BurntSushi/byteorder |
| clap * | 4.6.10 | MIT OR Apache-2.0 | https://github.com/clap-rs/clap |
| clap_builder | 4.6.10 | MIT OR Apache-2.0 | https://github.com/clap-rs/clap |
| clap_derive | 4.6.9 | MIT OR Apache-2.0 | https://github.com/clap-rs/clap |
| clap_lex | 1.1.2 | MIT OR Apache-2.0 | https://github.com/clap-rs/clap |
| colorchoice | 1.0.6 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| embedded-graphics * | 0.8.2 | MIT OR Apache-2.0 | https://github.com/embedded-graphics/embedded-graphics |
| embedded-graphics-core | 0.4.1 | MIT OR Apache-2.0 | https://github.com/embedded-graphics/embedded-graphics |
| env_filter | 2.1.0 | MIT OR Apache-2.0 | https://github.com/rust-cli/env_logger |
| env_logger * | 0.11.13 | MIT OR Apache-2.0 | https://github.com/rust-cli/env_logger |
| equivalent | 1.0.3 | Apache-2.0 OR MIT | https://github.com/indexmap-rs/equivalent |
| float-cmp | 0.9.0 | MIT | https://github.com/mikedilger/float-cmp |
| hashbrown | 0.17.2 | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown |
| heck | 0.5.0 | MIT OR Apache-2.0 | https://github.com/withoutboats/heck |
| indexmap | 2.15.0 | Apache-2.0 OR MIT | https://github.com/indexmap-rs/indexmap |
| is_terminal_polyfill | 1.70.2 | MIT OR Apache-2.0 | https://github.com/polyfill-rs/is_terminal_polyfill |
| itoa | 1.0.19 | MIT OR Apache-2.0 | https://github.com/dtolnay/itoa |
| jiff | 1.1.1 | Unlicense OR MIT | https://github.com/BurntSushi/jiff |
| jiff-core | 1.1.1 | Unlicense OR MIT | https://github.com/BurntSushi/jiff |
| log * | 0.4.35 | MIT OR Apache-2.0 | https://github.com/rust-lang/log |
| memchr | 2.8.4 | Unlicense OR MIT | https://github.com/BurntSushi/memchr |
| micromath | 2.2.0 | Apache-2.0 OR MIT | https://github.com/tarcieri/micromath |
| num-traits | 0.2.19 | MIT OR Apache-2.0 | https://github.com/rust-num/num-traits |
| proc-macro2 | 1.0.107 | MIT OR Apache-2.0 | https://github.com/dtolnay/proc-macro2 |
| quote | 1.0.47 | MIT OR Apache-2.0 | https://github.com/dtolnay/quote |
| regex | 1.13.2 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| regex-automata | 0.4.19 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| regex-syntax | 0.8.12 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| serde * | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| serde_core | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| serde_derive | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| serde_json * | 1.0.157 | MIT OR Apache-2.0 | https://github.com/serde-rs/json |
| serde_spanned | 0.6.9 | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| strsim | 0.11.1 | MIT | https://github.com/rapidfuzz/strsim-rs |
| syn | 3.0.10 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn |
| toml * | 0.8.23 | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| toml_datetime | 0.6.11 | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| toml_edit | 0.22.27 | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| toml_write | 0.1.2 | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | https://github.com/dtolnay/unicode-ident |
| utf8parse | 0.2.2 | Apache-2.0 OR MIT | https://github.com/alacritty/vte |
| winnow | 0.7.15 | MIT | https://github.com/winnow-rs/winnow |
| zmij | 1.0.23 | MIT | https://github.com/dtolnay/zmij |
