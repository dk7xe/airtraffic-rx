//! OGN-Tracker-Empfang: 868,2 / 868,4 MHz, 2-FSK mit 100 kchip/s, Manchester,
//! LDPC(208,160). ADS-L nutzt dasselbe Band und wird mit empfangen.
//! Protokollfakten aus der Referenz `pjalocha/ogn-tracker`;
//! der Code hier ist eigenständig geschrieben.
//!
//! FLARM-Pakete (proprietär, verschlüsselt) werden nicht dekodiert.

pub mod adsl;
pub mod demod;
pub mod ldpc;
pub mod packet;
