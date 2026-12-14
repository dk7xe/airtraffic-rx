//! Fahrzeugkategorie ("emitter category") aus der Kennungsmeldung, z. B. "A7".

/// Code aus Type Code (1-4 -> Satz D, C, B, A) und dem 3-Bit-Feld; 0 = keine Angabe.
pub fn code(type_code: u8, ca: u8) -> Option<String> {
    let set = match type_code {
        1 => 'D',
        2 => 'C',
        3 => 'B',
        4 => 'A',
        _ => return None,
    };
    (ca != 0).then(|| format!("{set}{ca}"))
}

/// Deutsche Kurzbezeichnung; `None` für reservierte Codes.
pub fn label(code: &str) -> Option<&'static str> {
    Some(match code {
        "A1" => "Kleinflugzeug",
        "A2" => "Regional/Business",
        "A3" => "Airliner",
        "A4" => "Airliner (B757)",
        "A5" => "Großraumflugzeug",
        "A6" => "Hochleistung",
        "A7" => "Hubschrauber",
        "B1" => "Segelflugzeug",
        "B2" => "Ballon/Luftschiff",
        "B3" => "Fallschirm",
        "B4" => "Ultraleicht",
        "B6" => "Drohne",
        "B7" => "Raumfahrzeug",
        "C1" => "Rettungsfahrzeug",
        "C2" => "Servicefahrzeug",
        "C3" | "C4" | "C5" => "Hindernis",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_codes() {
        assert_eq!(code(4, 7).as_deref(), Some("A7"));
        assert_eq!(code(3, 1).as_deref(), Some("B1"));
        assert_eq!(code(4, 0), None);
        assert_eq!(label("A7"), Some("Hubschrauber"));
        assert_eq!(label("B5"), None);
    }
}
