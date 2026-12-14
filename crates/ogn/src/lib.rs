//! OGN tracker reception: 868.2 / 868.4 MHz, 2-FSK at 100 kchip/s, Manchester,
//! LDPC(208,160). ADS-L uses the same band and is received as well.
//! Protocol facts from the reference `pjalocha/ogn-tracker`;
//! the code here is written independently.
//!
//! FLARM packets (proprietary, encrypted) are not decoded.

pub mod adsl;
pub mod demod;
pub mod ldpc;
pub mod packet;
