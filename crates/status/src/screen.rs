//! Screen layout: the status becomes lines of text, and these become pixels.

use crate::Status;
use embedded_graphics::{
    mono_font::{
        iso_8859_1::{FONT_7X13, FONT_7X13_BOLD},
        MonoTextStyle,
    },
    pixelcolor::Rgb565,
    prelude::*,
    text::{Baseline, Text},
};
use std::convert::Infallible;
use std::time::Instant;

pub const WIDTH: usize = 320;
pub const HEIGHT: usize = 240;
const LINE_HEIGHT: i32 = 14;

/// RGB565 image in memory.
pub struct Canvas {
    pub pixels: Vec<u16>,
}

impl OriginDimensions for Canvas {
    fn size(&self) -> Size {
        Size::new(WIDTH as u32, HEIGHT as u32)
    }
}

impl DrawTarget for Canvas {
    type Color = Rgb565;
    type Error = Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Rgb565>>,
    {
        for Pixel(p, color) in pixels {
            if (0..WIDTH as i32).contains(&p.x) && (0..HEIGHT as i32).contains(&p.y) {
                self.pixels[p.y as usize * WIDTH + p.x as usize] = color.into_storage();
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Style {
    Header,
    Normal,
    Good,
    Bad,
    /// interface connected (green, bold)
    Up,
    /// interface not connected (red, bold)
    Down,
}

/// Great circle distance in km.
fn distance_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let d_lat = (lat2 - lat1).to_radians();
    let d_lon = (lon2 - lon1).to_radians();
    let a = (d_lat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (d_lon / 2.0).sin().powi(2);
    6371.0 * 2.0 * a.sqrt().asin()
}

fn opt<T>(v: Option<T>, f: impl Fn(T) -> String) -> String {
    v.map(f).unwrap_or_else(|| "-".into())
}

fn height_m(metres: f64, metric: bool) -> String {
    if metric {
        format!("{metres:.0} m")
    } else {
        format!("{:.0} ft", metres / 0.3048)
    }
}

fn height_ft(feet: i32, metric: bool) -> String {
    if metric {
        format!("{:.0} m", f64::from(feet) * 0.3048)
    } else {
        format!("{feet} ft")
    }
}

fn speed(knots: f64, metric: bool) -> String {
    if metric {
        format!("{:.0} km/h", knots * 1.852)
    } else {
        format!("{knots:.0} kt")
    }
}

fn distance(km: f64, metric: bool) -> String {
    if metric {
        format!("{km:.1} km")
    } else {
        format!("{:.1} NM", km / 1.852)
    }
}

/// A piece of text in one colour; a line consists of one or more of them.
pub type Row = Vec<(Style, String)>;

/// The text lines of the display.
pub fn lines(s: &Status, now: Instant) -> Vec<Row> {
    use Style::*;
    let mut out = Vec::new();
    let g = &s.gps;

    out.push((Header, "GPS".into()));
    let (style, fix) = match (g.connected, g.quality) {
        (false, _) => (Bad, "no receiver"),
        (true, 0) => (Bad, "no fix"),
        _ if g.mode == 2 => (Good, "2D fix"),
        _ => (Good, "3D fix"),
    };
    out.push((
        style,
        format!(
            "{fix}   Sat: {} used / {} visible",
            g.satellites_used, g.satellites_view
        ),
    ));
    match (g.lat, g.lon) {
        (Some(la), Some(lo)) => out.push((Normal, format!("Pos {la:.5}  {lo:.5}"))),
        _ => out.push((Normal, "Pos -".into())),
    }
    out.push((Normal, format!("Alt {}", opt(g.alt_m, |a| height_m(a, s.metric)))));

    out.push((Header, "AIRTRAFFIC".into()));
    if s.adsb_online {
        out.push((
            Normal,
            format!("ADS-B {:>8} msg  {} aircraft", s.adsb_messages, s.adsb_aircraft),
        ));
    } else {
        out.push((Bad, format!("ADS-B {:>8} msg  no dongle", s.adsb_messages)));
    }
    let count = |v: Option<u64>| opt(v, |n| format!("{n:>8} msg")).replace('-', "not active");
    out.push((Normal, format!("OGN   {}", count(s.ogn_messages))));
    out.push((Normal, format!("ADS-L {}", count(s.adsl_messages))));

    // Age and level are in the heading, so that the line below has room for the type.
    let header = match &s.beacon {
        Some(b) => format!(
            "LAST SIGNAL  ({} s ago, level {})",
            now.saturating_duration_since(b.received).as_secs(),
            b.signal
        ),
        None => "LAST SIGNAL".into(),
    };
    out.push((Header, header));
    match &s.beacon {
        Some(b) => {
            out.push((
                Good,
                format!(
                    "{} {:06X} {:<8} {}",
                    b.protocol,
                    b.id,
                    b.callsign.as_deref().unwrap_or(""),
                    b.kind.unwrap_or("Unknown type")
                ),
            ));
            out.push((
                Normal,
                format!(
                    "Alt {}  GS {}  Trk {}",
                    opt(b.alt_ft, |v| height_ft(v, s.metric)),
                    opt(b.speed_kt, |v| speed(v, s.metric)),
                    opt(b.track_deg, |v| format!("{v:.0}°")),
                ),
            ));
            let own = s.fixed_position.or(g.lat.zip(g.lon));
            let dist = match (own, b.lat, b.lon) {
                (Some((a, o)), Some(la), Some(lo)) => {
                    format!("  {}", distance(distance_km(a, o, la, lo), s.metric))
                }
                _ => String::new(),
            };
            out.push((
                Normal,
                match (b.lat, b.lon) {
                    (Some(la), Some(lo)) => format!("Pos {la:.4} {lo:.4}{dist}"),
                    _ => "Pos -".into(),
                },
            ));
        }
        None => out.push((Normal, "nothing received yet".into())),
    }
    // The network is always at the bottom edge.
    while out.len() < 12 {
        out.push((Normal, String::new()));
    }

    let mut rows: Vec<Row> = out.into_iter().map(|span| vec![span]).collect();
    let link = |up: bool| if up { Up } else { Down };
    rows.push(vec![
        (Header, "NETWORK - ".into()),
        (link(s.lan_up), "LAN".into()),
        (Header, " - ".into()),
        (link(s.wlan_up), "WLAN".into()),
    ]);
    let mut out = Vec::new();
    out.push((Normal, format!("Host {}", s.hostname.as_deref().unwrap_or("-"))));
    out.push((Normal, format!("IPv4 {}", s.ipv4.as_deref().unwrap_or("-"))));
    out.push((Normal, format!("IPv6 {}", s.ipv6.as_deref().unwrap_or("-"))));
    out.push(match s.internet {
        Some(true) => (Good, "Internet: connected".into()),
        Some(false) => (Bad, "Internet: unreachable".into()),
        None => (Normal, "Internet: checking".into()),
    });
    rows.extend(out.into_iter().map(|span| vec![span]));
    rows
}

/// Draws the status into `canvas`.
pub fn render(s: &Status, now: Instant, canvas: &mut Canvas) {
    canvas.pixels.fill(0);
    for (i, row) in lines(s, now).iter().enumerate() {
        let y = 1 + i as i32 * LINE_HEIGHT;
        let mut at = Point::new(3, y);
        for (style, text) in row {
            let (font, color) = match style {
                Style::Header => (&FONT_7X13_BOLD, Rgb565::CYAN),
                Style::Normal => (&FONT_7X13, Rgb565::WHITE),
                Style::Good => (&FONT_7X13, Rgb565::GREEN),
                Style::Bad => (&FONT_7X13, Rgb565::CSS_ORANGE),
                Style::Up => (&FONT_7X13_BOLD, Rgb565::GREEN),
                Style::Down => (&FONT_7X13_BOLD, Rgb565::RED),
            };
            let style = MonoTextStyle::new(font, color);
            // `draw` returns the position after the text for the next piece.
            // The error type is `Infallible`, so the pattern always matches.
            let Ok(next) = Text::with_baseline(text, at, style, Baseline::Top).draw(canvas);
            at = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Beacon;

    #[test]
    fn fits_on_screen() {
        let now = Instant::now();
        let mut s = Status {
            adsb_online: true,
            adsb_messages: 99_999_999,
            hostname: Some("airtraffic-rx".into()),
            ipv4: Some("255.255.255.255".into()),
            ipv6: Some("2001:0db8:1234:5678:9abc:def0:1234:5678".into()),
            beacon: Some(Beacon {
                protocol: "ADS-B",
                id: 0x4840D6,
                callsign: Some("KLM1023".into()),
                kind: Some("Emergency vehicle"),
                alt_ft: Some(38000),
                speed_kt: Some(450.0),
                track_deg: Some(182.0),
                lat: Some(-52.25720),
                lon: Some(-103.91937),
                signal: 255,
                received: now,
            }),
            ..Status::default()
        };
        s.gps.lat = Some(-48.0);
        s.gps.lon = Some(-111.0);
        s.metric = true;
        let l = lines(&s, now);
        assert!(l.len() * LINE_HEIGHT as usize <= HEIGHT);
        for row in &l {
            let chars: usize = row.iter().map(|(_, t)| t.chars().count()).sum();
            assert!(chars * 7 + 3 <= WIDTH, "too long: {row:?}");
        }
    }

    #[test]
    fn values_in_both_unit_systems() {
        assert_eq!(height_ft(1000, true), "305 m");
        assert_eq!(height_ft(1000, false), "1000 ft");
        assert_eq!(height_m(304.8, false), "1000 ft");
        assert_eq!(speed(100.0, true), "185 km/h");
        assert_eq!(distance(1.852, false), "1.0 NM");
        assert_eq!(distance(1.852, true), "1.9 km");
    }

    #[test]
    fn network_header_shows_link_state() {
        let s = Status {
            lan_up: true,
            ..Status::default()
        };
        let rows = lines(&s, Instant::now());
        let header = rows.iter().find(|r| r[0].1.starts_with("NETWORK")).unwrap();
        assert_eq!(header[1], (Style::Up, "LAN".to_string()));
        assert_eq!(header[3], (Style::Down, "WLAN".to_string()));
    }
}
