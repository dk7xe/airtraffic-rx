//! Airspaces for the map, read from `airspace.txt` in OpenAir format next to the
//! configuration file. The file is not part of this project.

use serde::Serialize;
use std::path::Path;

pub const AIRSPACE_FILE: &str = "airspace.txt";

/// Angle between two points of a circle or arc.
const STEP_DEG: f64 = 5.0;

/// Latitude and longitude in degrees.
type Point = (f64, f64);

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Airspace {
    pub name: String,
    pub class: String,
    /// lower and upper limit as written in the file, e.g. "GND", "FL 100"
    pub floor: String,
    pub ceiling: String,
    pub points: Vec<Point>,
}

/// The airspaces of the file in `dir`; empty if there is none.
pub fn load(dir: &Path) -> Vec<Airspace> {
    let Ok(bytes) = std::fs::read(dir.join(AIRSPACE_FILE)) else {
        return Vec::new();
    };
    // Many of these files are Latin-1, not UTF-8.
    let text = String::from_utf8(bytes)
        .unwrap_or_else(|e| e.into_bytes().iter().map(|&b| char::from(b)).collect());
    parse(&text)
}

/// "52:24:00 N" or "52:24.5N" -> degrees
fn angle(text: &str, negative: bool) -> Option<f64> {
    let mut degrees = 0.0;
    for (part, divisor) in text.trim().split(':').zip([1.0, 60.0, 3600.0]) {
        degrees += part.trim().parse::<f64>().ok()? / divisor;
    }
    Some(if negative { -degrees } else { degrees })
}

/// "52:24:00 N 009:41:00 E"
fn point(text: &str) -> Option<Point> {
    let text = text.trim().to_ascii_uppercase();
    let lat_end = text.find(['N', 'S'])?;
    let lon = &text[lat_end + 1..];
    let lon_end = lon.find(['E', 'W'])?;
    let lat = angle(&text[..lat_end], text.as_bytes()[lat_end] == b'S')?;
    let lon = angle(&lon[..lon_end], lon.as_bytes()[lon_end] == b'W')?;
    (lat.abs() <= 90.0 && lon.abs() <= 180.0).then_some((lat, lon))
}

/// Point at `radius` nautical miles from `centre` (flat earth, good for a few hundred km).
fn destination(centre: Point, radius: f64, bearing: f64) -> Point {
    let (sin, cos) = bearing.to_radians().sin_cos();
    let lat = centre.0 + radius / 60.0 * cos;
    let lon = centre.1 + radius / 60.0 * sin / centre.0.to_radians().cos().max(0.01);
    (lat, lon)
}

/// Distance in nautical miles and bearing from `centre` to `p`.
fn polar(centre: Point, p: Point) -> (f64, f64) {
    let y = (p.0 - centre.0) * 60.0;
    let x = (p.1 - centre.1) * 60.0 * centre.0.to_radians().cos();
    (x.hypot(y), x.atan2(y).to_degrees())
}

/// Appends an arc from bearing `from` to `to`; the radius changes evenly.
fn arc(points: &mut Vec<Point>, centre: Point, radius: (f64, f64), from: f64, to: f64, clockwise: bool) {
    let mut sweep = if clockwise { to - from } else { from - to }.rem_euclid(360.0);
    if sweep == 0.0 {
        sweep = 360.0;
    }
    let steps = (sweep / STEP_DEG).ceil().max(1.0) as u32;
    let direction = if clockwise { 1.0 } else { -1.0 };
    for i in 0..=steps {
        let part = f64::from(i) / f64::from(steps);
        let r = radius.0 + (radius.1 - radius.0) * part;
        points.push(destination(centre, r, from + direction * sweep * part));
    }
}

pub fn parse(text: &str) -> Vec<Airspace> {
    let mut all = Vec::new();
    let mut current: Option<Airspace> = None;
    // set by "V X=" and "V D=", valid within one airspace
    let mut centre: Option<Point> = None;
    let mut clockwise = true;
    let mut finish = |a: Option<Airspace>| {
        if let Some(mut a) = a.filter(|a| a.points.len() >= 3) {
            let round = |v: f64| (v * 1e5).round() / 1e5;
            a.points.iter_mut().for_each(|p| *p = (round(p.0), round(p.1)));
            all.push(a);
        }
    };
    for line in text.lines() {
        let line = line.split('*').next().unwrap_or("").trim();
        let (command, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        if command.eq_ignore_ascii_case("AC") {
            finish(current.take());
            current = Some(Airspace {
                class: rest.to_string(),
                ..Airspace::default()
            });
            centre = None;
            clockwise = true;
            continue;
        }
        let Some(a) = current.as_mut() else {
            continue;
        };
        match command.to_ascii_uppercase().as_str() {
            "AN" => a.name = rest.to_string(),
            "AL" => a.floor = rest.to_string(),
            "AH" => a.ceiling = rest.to_string(),
            "DP" => a.points.extend(point(rest)),
            "V" => {
                if let Some((key, value)) = rest.split_once('=') {
                    match key.trim() {
                        "X" | "x" => centre = point(value),
                        "D" | "d" => clockwise = value.trim() != "-",
                        _ => {}
                    }
                }
            }
            // circle: radius in nautical miles
            "DC" => {
                if let (Some(c), Ok(r)) = (centre, rest.parse::<f64>()) {
                    arc(&mut a.points, c, (r, r), 0.0, 360.0, true);
                }
            }
            // arc: radius, start and end bearing
            "DA" => {
                let v: Vec<f64> = rest.split(',').filter_map(|v| v.trim().parse().ok()).collect();
                if let (Some(c), &[r, from, to]) = (centre, v.as_slice()) {
                    arc(&mut a.points, c, (r, r), from, to, clockwise);
                }
            }
            // arc between two points
            "DB" => {
                let ends = rest.split_once(',').and_then(|(s, e)| Some((point(s)?, point(e)?)));
                if let (Some(c), Some((start, end))) = (centre, ends) {
                    let (start_radius, from) = polar(c, start);
                    let (end_radius, to) = polar(c, end);
                    arc(&mut a.points, c, (start_radius, end_radius), from, to, clockwise);
                }
            }
            _ => {}
        }
    }
    finish(current);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Point, b: Point) -> bool {
        (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3
    }

    #[test]
    fn reads_polygons_circles_and_arcs() {
        let all = parse(
            "* comment\n\
             AC D\nAN CTR Test\nAL GND\nAH 3500 ft MSL\n\
             DP 50:00:00 N 010:00:00 E\nDP 50:30:00N 010:00:00E\nDP 50:30.0 N 011:00 E\n\
             AC R\nAN Circle\nV X=00:00:00 N 010:00:00 E\nDC 60\n\
             AC C\nAN Arcs\nV D=-\nV X=00:00:00 N 000:00:00 E\n\
             DB 01:00:00 N 000:00:00 E , 00:00:00 N 001:00:00 E\n",
        );
        assert_eq!(all.len(), 3);
        let ctr = &all[0];
        assert_eq!((ctr.name.as_str(), ctr.class.as_str()), ("CTR Test", "D"));
        assert_eq!((ctr.floor.as_str(), ctr.ceiling.as_str()), ("GND", "3500 ft MSL"));
        assert_eq!(ctr.points, [(50.0, 10.0), (50.5, 10.0), (50.5, 11.0)]);
        // 60 NM are one degree; the circle starts in the north and runs via the east
        let circle = &all[1].points;
        assert!(near(circle[0], (1.0, 10.0)) && near(circle[18], (0.0, 11.0)));
        // counterclockwise from north to east is the long way round (270 degrees)
        let arcs = &all[2].points;
        assert_eq!(arcs.len(), 55);
        assert!(near(arcs[18], (0.0, -1.0)) && near(arcs[54], (0.0, 1.0)));
    }

    #[test]
    fn ignores_broken_input() {
        assert!(parse("AC D\nDP nonsense\nDC 5\nV X=\nDB 1,2\n").is_empty());
        assert!(load(Path::new("does-not-exist")).is_empty());
    }
}
