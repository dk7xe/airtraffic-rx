# Third-party software, sources and licenses

As of 2026-12-14. The source code of airtraffic-rx is released under the BSD 3-Clause
License, see [LICENSE](LICENSE). No third-party source code is included in this repository.

## System libraries (installed on the Pi, dynamically linked)

| Software | License | Source |
|---|---|---|
| librtlsdr (Osmocom rtl-sdr) | GPL-2.0-or-later | https://gitea.osmocom.org/sdr/rtl-sdr |
| libusb-1.0 (used by librtlsdr) | LGPL-2.1-or-later | https://github.com/libusb/libusb |

**Important for built programs:** the `rtlsdr` feature links against librtlsdr (GPL).
Anyone who passes on a program built this way (binary, SD card image) has to comply with
the GPL for it, regardless of the license of this source code.

## Services (separate programs, used only through their interfaces)

| Software | License | Source |
|---|---|---|
| gpsd (JSON over TCP) | BSD-2-Clause | https://gpsd.io |
| chrony (time from gpsd) | GPL-2.0 | https://chrony-project.org |

## Web map (loaded by the browser at run time)

| Software / data | License | Source |
|---|---|---|
| Leaflet 1.9.4 | BSD-2-Clause | https://leafletjs.com (via unpkg.com) |
| OpenStreetMap map data | ODbL 1.0, attribution shown on the map | https://www.openstreetmap.org/copyright |

The tiles from tile.openstreetmap.org are also subject to the tile usage policy:
https://operations.osmfoundation.org/policies/tiles/

## Protocols and references

- **Mode S / ADS-B:** own implementation of the publicly described methods (CRC, CPR).
  Test values from Junzi Sun, "The 1090MHz Riddle", https://mode-s.org
- **ADS-L:** own implementation following EASA "ADS-L 4 SRD-860", Issue 2
  (https://www.easa.europa.eu). The specification is not included in the repository.
- **OGN tracker:** own code; the protocol facts (radio parameters, frame layout, field
  encoding) come from https://github.com/pjalocha/ogn-tracker by Pawel Jalocha. No license
  file was found there, so nothing is copied from it. Every user downloads the LDPC parity
  check table (`ldpc.cpp`) themselves; it is only read at run time and must not be
  committed.

## TLS

HTTPS uses `rustls` with the cryptography library AWS-LC (crates `aws-lc-rs` and
`aws-lc-sys`, compiled from source during the build). Their license files are shipped with
the crates.

## Fonts

The display fonts come from `embedded-graphics` and are derived from the public domain X11
"misc-fixed" fonts.

## Rust crates (downloaded by Cargo)

`*` = direct dependency. The full license texts are shipped with the crates.

| Crate | Version | License (SPDX) | Source |
|---|---|---|---|
| aho-corasick | 1.1.5 | Unlicense OR MIT | https://github.com/BurntSushi/aho-corasick |
| anstream | 1.0.1 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| anstyle | 1.0.15 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| anstyle-parse | 1.0.1 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| anstyle-query | 1.1.6 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| anyhow * | 1.0.105 | MIT OR Apache-2.0 | https://github.com/dtolnay/anyhow |
| asn1-rs | 0.7.2 | MIT OR Apache-2.0 | https://github.com/rusticata/asn1-rs.git |
| asn1-rs-derive | 0.6.0 | MIT OR Apache-2.0 | https://github.com/rusticata/asn1-rs.git |
| asn1-rs-impl | 0.2.0 | MIT OR Apache-2.0 | https://github.com/rusticata/asn1-rs.git |
| autocfg | 1.5.2 | Apache-2.0 OR MIT | https://github.com/cuviper/autocfg |
| aws-lc-rs | 1.20.0 | ISC AND (Apache-2.0 OR ISC) | https://github.com/aws/aws-lc-rs |
| aws-lc-sys | 0.48.0 | ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0) | https://github.com/aws/aws-lc-rs |
| az | 1.2.1 | MIT OR Apache-2.0 | https://gitlab.com/tspiteri/az |
| byteorder | 1.5.1 | Unlicense OR MIT | https://github.com/BurntSushi/byteorder |
| cc | 1.14.0 | MIT OR Apache-2.0 | https://github.com/rust-lang/cc-rs |
| cfg-if | 1.0.5 | MIT OR Apache-2.0 | https://github.com/rust-lang/cfg-if |
| clap * | 4.6.10 | MIT OR Apache-2.0 | https://github.com/clap-rs/clap |
| clap_builder | 4.6.10 | MIT OR Apache-2.0 | https://github.com/clap-rs/clap |
| clap_derive | 4.6.9 | MIT OR Apache-2.0 | https://github.com/clap-rs/clap |
| clap_lex | 1.1.2 | MIT OR Apache-2.0 | https://github.com/clap-rs/clap |
| cmake | 0.1.58 | MIT OR Apache-2.0 | https://github.com/rust-lang/cmake-rs |
| colorchoice | 1.0.6 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| data-encoding | 2.11.1 | MIT | https://github.com/ia0/data-encoding |
| der-parser | 10.0.0 | MIT OR Apache-2.0 | https://github.com/rusticata/der-parser.git |
| deranged | 0.5.9 | MIT OR Apache-2.0 | https://github.com/jhpratt/deranged |
| displaydoc | 0.2.7 | MIT OR Apache-2.0 | https://github.com/yaahc/displaydoc |
| dunce | 1.0.5 | CC0-1.0 OR MIT-0 OR Apache-2.0 | https://gitlab.com/kornelski/dunce |
| embedded-graphics * | 0.8.2 | MIT OR Apache-2.0 | https://github.com/embedded-graphics/embedded-graphics |
| embedded-graphics-core | 0.4.1 | MIT OR Apache-2.0 | https://github.com/embedded-graphics/embedded-graphics |
| env_filter | 2.1.0 | MIT OR Apache-2.0 | https://github.com/rust-cli/env_logger |
| env_logger * | 0.11.13 | MIT OR Apache-2.0 | https://github.com/rust-cli/env_logger |
| equivalent | 1.0.3 | Apache-2.0 OR MIT | https://github.com/indexmap-rs/equivalent |
| find-msvc-tools | 0.1.18 | MIT OR Apache-2.0 | https://github.com/rust-lang/cc-rs |
| float-cmp | 0.9.0 | MIT | https://github.com/mikedilger/float-cmp |
| getrandom | 0.2.17 | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom |
| hashbrown | 0.17.2 | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown |
| heck | 0.5.0 | MIT OR Apache-2.0 | https://github.com/withoutboats/heck |
| indexmap | 2.15.0 | Apache-2.0 OR MIT | https://github.com/indexmap-rs/indexmap |
| is_terminal_polyfill | 1.70.2 | MIT OR Apache-2.0 | https://github.com/polyfill-rs/is_terminal_polyfill |
| itoa | 1.0.19 | MIT OR Apache-2.0 | https://github.com/dtolnay/itoa |
| jiff | 1.1.1 | Unlicense OR MIT | https://github.com/BurntSushi/jiff |
| jiff-core | 1.1.1 | Unlicense OR MIT | https://github.com/BurntSushi/jiff |
| jobserver | 0.1.35 | MIT OR Apache-2.0 | https://github.com/rust-lang/jobserver-rs |
| lazy_static | 1.5.1 | MIT OR Apache-2.0 | https://github.com/rust-lang-nursery/lazy-static.rs |
| libc | 0.2.191 | MIT OR Apache-2.0 | https://github.com/rust-lang/libc |
| log * | 0.4.35 | MIT OR Apache-2.0 | https://github.com/rust-lang/log |
| memchr | 2.8.4 | Unlicense OR MIT | https://github.com/BurntSushi/memchr |
| micromath | 2.2.0 | Apache-2.0 OR MIT | https://github.com/tarcieri/micromath |
| minimal-lexical | 0.2.1 | MIT OR Apache-2.0 | https://github.com/Alexhuszagh/minimal-lexical |
| nom | 7.1.3 | MIT | https://github.com/Geal/nom |
| num-bigint | 0.4.8 | MIT OR Apache-2.0 | https://github.com/rust-num/num-bigint |
| num-conv | 0.2.2 | MIT OR Apache-2.0 | https://github.com/jhpratt/num-conv |
| num-integer | 0.1.47 | MIT OR Apache-2.0 | https://github.com/rust-num/num-integer |
| num-traits | 0.2.19 | MIT OR Apache-2.0 | https://github.com/rust-num/num-traits |
| oid-registry | 0.8.1 | MIT OR Apache-2.0 | https://github.com/rusticata/oid-registry.git |
| once_cell | 1.21.4 | MIT OR Apache-2.0 | https://github.com/matklad/once_cell |
| pkg-config | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/pkg-config-rs |
| powerfmt | 0.2.1 | MIT OR Apache-2.0 | https://github.com/jhpratt/powerfmt |
| proc-macro2 | 1.0.107 | MIT OR Apache-2.0 | https://github.com/dtolnay/proc-macro2 |
| quote | 1.0.47 | MIT OR Apache-2.0 | https://github.com/dtolnay/quote |
| regex | 1.13.2 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| regex-automata | 0.4.19 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| regex-syntax | 0.8.12 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| ring | 0.17.14 | Apache-2.0 AND ISC | https://github.com/briansmith/ring |
| rusticata-macros | 4.1.0 | MIT OR Apache-2.0 | https://github.com/rusticata/rusticata-macros.git |
| rustls * | 0.23.49 | Apache-2.0 OR ISC OR MIT | https://github.com/rustls/rustls |
| rustls-pki-types | 1.16.0 | MIT OR Apache-2.0 | https://github.com/rustls/pki-types |
| rustls-webpki | 0.103.17 | ISC | https://github.com/rustls/webpki |
| serde * | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| serde_core | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| serde_derive | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| serde_json * | 1.0.157 | MIT OR Apache-2.0 | https://github.com/serde-rs/json |
| serde_spanned | 0.6.9 | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| shlex | 2.0.1 | MIT OR Apache-2.0 | https://github.com/comex/rust-shlex |
| strsim | 0.11.1 | MIT | https://github.com/rapidfuzz/strsim-rs |
| subtle | 2.6.1 | BSD-3-Clause | https://github.com/dalek-cryptography/subtle |
| syn | 2.0.119 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn |
| syn | 3.0.10 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn |
| synstructure | 0.13.2 | MIT | https://github.com/mystor/synstructure |
| thiserror | 2.0.21 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| thiserror-impl | 2.0.21 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| time | 0.3.55 | MIT OR Apache-2.0 | https://github.com/time-rs/time |
| time-core | 0.1.9 | MIT OR Apache-2.0 | https://github.com/time-rs/time |
| time-macros | 0.2.32 | MIT OR Apache-2.0 | https://github.com/time-rs/time |
| toml * | 0.8.23 | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| toml_datetime | 0.6.11 | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| toml_edit | 0.22.27 | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| toml_write | 0.1.2 | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | https://github.com/dtolnay/unicode-ident |
| untrusted | 0.7.1 | ISC | https://github.com/briansmith/untrusted |
| untrusted | 0.9.0 | ISC | https://github.com/briansmith/untrusted |
| utf8parse | 0.2.2 | Apache-2.0 OR MIT | https://github.com/alacritty/vte |
| winnow | 0.7.15 | MIT | https://github.com/winnow-rs/winnow |
| x509-parser * | 0.18.1 | MIT OR Apache-2.0 | https://github.com/rusticata/x509-parser.git |
| zeroize | 1.9.2 | Apache-2.0 OR MIT | https://github.com/RustCrypto/utils |
| zmij | 1.0.23 | MIT | https://github.com/dtolnay/zmij |
