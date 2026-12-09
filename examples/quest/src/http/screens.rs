//! What Quest's native screens share: its colour, the status line, and how they say distances,
//! directions, places and what a checkpoint asks.

use laravel::session::Session;

use crate::models::Kind;

/// Quest's colour, for buttons, switches and links: grape.
pub const ACCENT: &str = "#7c3aed";

/// The status the last request flashed, for the screen to show as it appears.
pub fn status(session: &Session) -> String {
    session.get::<String>("status").unwrap_or_default()
}

/// How far: `here`, `120 m`, `1.4 km`.
pub fn distance(metres: f64) -> String {
    if metres < 15.0 {
        "here".to_owned()
    } else if metres < 1000.0 {
        format!("{} m", metres.round())
    } else {
        format!("{:.1} km", metres / 1000.0)
    }
}

/// Which way, from degrees: `north-east`.
pub fn compass(degrees: f64) -> &'static str {
    const POINTS: [&str; 8] = [
        "north",
        "north-east",
        "east",
        "south-east",
        "south",
        "south-west",
        "west",
        "north-west",
    ];
    let index = (degrees.rem_euclid(360.0) / 45.0).round() as usize % 8;
    POINTS[index]
}

/// `1st`, `2nd`, `3rd`, `4th`...
pub fn ordinal(rank: i64) -> String {
    let suffix = match (rank % 100, rank % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{rank}{suffix}")
}

/// What a checkpoint asks, as its badge says it.
pub const fn label(kind: Kind) -> &'static str {
    match kind {
        Kind::Scan => "Scan the code",
        Kind::Photo => "Take a photo",
        Kind::Answer => "Solve the riddle",
        Kind::Voice => "Say it out loud",
    }
}

/// Its icon, drawn by Material on Android and SF Symbols on iOS.
pub const fn icon(kind: Kind) -> &'static str {
    match kind {
        Kind::Scan => "qr",
        Kind::Photo => "camera",
        Kind::Answer => "note",
        Kind::Voice => "mic",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_directions_and_places_read_as_people_say_them() {
        assert_eq!(distance(9.0), "here");
        assert_eq!(distance(120.4), "120 m");
        assert_eq!(distance(1_420.0), "1.4 km");
        assert_eq!(compass(0.0), "north");
        assert_eq!(compass(50.0), "north-east");
        assert_eq!(compass(-90.0), "west");
        assert_eq!(compass(359.0), "north");
        assert_eq!(ordinal(1), "1st");
        assert_eq!(ordinal(2), "2nd");
        assert_eq!(ordinal(3), "3rd");
        assert_eq!(ordinal(11), "11th");
        assert_eq!(ordinal(22), "22nd");
        assert_eq!(ordinal(104), "104th");
    }
}
