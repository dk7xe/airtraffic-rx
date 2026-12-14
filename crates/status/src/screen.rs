//! Bildschirmaufbau: aus dem Status werden Textzeilen und daraus Pixel.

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

/// RGB565-Bild im Speicher.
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
    /// Schnittstelle verbunden (grün, fett)
    Up,
    /// Schnittstelle nicht verbunden (rot, fett)
    Down,
}

/// Großkreisentfernung in km.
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

/// Ein Textabschnitt in einer Farbe; eine Zeile besteht aus einem oder mehreren.
pub type Row = Vec<(Style, String)>;

/// Die Textzeilen der Anzeige.
pub fn lines(s: &Status, now: Instant) -> Vec<Row> {
    use Style::*;
    let mut out = Vec::new();
    let g = &s.gps;

    out.push((Header, "GPS".into()));
    let (style, fix) = match (g.connected, g.quality) {
        (false, _) => (Bad, "kein Empfänger"),
        (true, 0) => (Bad, "kein Fix"),
        _ if g.mode == 2 => (Good, "2D-Fix"),
        _ => (Good, "3D-Fix"),
    };
    out.push((
        style,
        format!(
            "{fix}   Sat: {} genutzt / {} sichtbar",
            g.satellites_used, g.satellites_view
        ),
    ));
    match (g.lat, g.lon) {
        (Some(la), Some(lo)) => out.push((Normal, format!("Pos {la:.5}  {lo:.5}"))),
        _ => out.push((Normal, "Pos -".into())),
    }
    out.push((Normal, format!("Höhe {}", opt(g.alt_m, |a| format!("{a:.0} m")))));

    out.push((Header, "AIRTRAFFIC".into()));
    if s.adsb_online {
        out.push((
            Normal,
            format!("ADS-B {:>8} Msg  {} Flugzeuge", s.adsb_messages, s.adsb_aircraft),
        ));
    } else {
        out.push((Bad, format!("ADS-B {:>8} Msg  kein Dongle", s.adsb_messages)));
    }
    let count = |v: Option<u64>| opt(v, |n| format!("{n:>8} Msg")).replace('-', "noch nicht aktiv");
    out.push((Normal, format!("OGN   {}", count(s.ogn_messages))));
    out.push((Normal, format!("ADS-L {}", count(s.adsl_messages))));

    // Alter und Pegel stehen in der Überschrift, damit die Zeile darunter Platz für den Typ hat.
    let header = match &s.beacon {
        Some(b) => format!(
            "LETZTES SIGNAL  (vor {} s, Pegel {})",
            now.saturating_duration_since(b.received).as_secs(),
            b.signal
        ),
        None => "LETZTES SIGNAL".into(),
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
                    b.kind.unwrap_or("Typ unbekannt")
                ),
            ));
            out.push((
                Normal,
                format!(
                    "Alt {}  GS {}  Kurs {}",
                    opt(b.alt_ft, |v| format!("{v} ft")),
                    opt(b.speed_kt, |v| format!("{v:.0} kt")),
                    opt(b.track_deg, |v| format!("{v:.0}°")),
                ),
            ));
            let dist = match (g.lat, g.lon, b.lat, b.lon) {
                (Some(a), Some(o), Some(la), Some(lo)) => {
                    format!("  {:.1} km", distance_km(a, o, la, lo))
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
        None => out.push((Normal, "noch nichts empfangen".into())),
    }
    // Netzwerk steht immer am unteren Rand.
    while out.len() < 12 {
        out.push((Normal, String::new()));
    }

    let mut rows: Vec<Row> = out.into_iter().map(|span| vec![span]).collect();
    let link = |up: bool| if up { Up } else { Down };
    rows.push(vec![
        (Header, "NETZWERK - ".into()),
        (link(s.lan_up), "LAN".into()),
        (Header, " - ".into()),
        (link(s.wlan_up), "WLAN".into()),
    ]);
    let mut out = Vec::new();
    out.push((Normal, format!("Host {}", s.hostname.as_deref().unwrap_or("-"))));
    out.push((Normal, format!("IPv4 {}", s.ipv4.as_deref().unwrap_or("-"))));
    out.push((Normal, format!("IPv6 {}", s.ipv6.as_deref().unwrap_or("-"))));
    out.push(match s.internet {
        Some(true) => (Good, "Internet: verbunden".into()),
        Some(false) => (Bad, "Internet: nicht erreichbar".into()),
        None => (Normal, "Internet: wird geprüft".into()),
    });
    rows.extend(out.into_iter().map(|span| vec![span]));
    rows
}

/// Zeichnet den Status in `canvas`.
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
            // `draw` liefert die Position hinter dem Text für den nächsten Abschnitt.
            // Der Fehlertyp ist `Infallible`, das Muster passt also immer.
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
                kind: Some("Großraumflugzeug"),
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
        let l = lines(&s, now);
        assert!(l.len() * LINE_HEIGHT as usize <= HEIGHT);
        for row in &l {
            let chars: usize = row.iter().map(|(_, t)| t.chars().count()).sum();
            assert!(chars * 7 + 3 <= WIDTH, "zu lang: {row:?}");
        }
    }

    #[test]
    fn network_header_shows_link_state() {
        let s = Status {
            lan_up: true,
            ..Status::default()
        };
        let rows = lines(&s, Instant::now());
        let header = rows.iter().find(|r| r[0].1.starts_with("NETZWERK")).unwrap();
        assert_eq!(header[1], (Style::Up, "LAN".to_string()));
        assert_eq!(header[3], (Style::Down, "WLAN".to_string()));
    }
}
