//! length units + materials ; a model file has no unit, user says (= python `application/units.py`)

pub const UNITS: [&str; 4] = ["mm", "cm", "m", "in"];

pub fn to_mm(unit: &str) -> f64 {
    match unit {
        "cm" => 10.0,
        "m" => 1000.0,
        "in" => 25.4,
        _ => 1.0,
    }
}

pub fn convert(value: f64, source: &str, target: &str) -> f64 {
    value * to_mm(source) / to_mm(target)
}

/// (name, g/cm³)
pub const MATERIALS: [(&str, f64); 10] = [("PLA", 1.24), ("PETG", 1.27), ("ABS", 1.04), ("Nylon", 1.14), ("Resin", 1.10), ("Aluminium", 2.70),
                                          ("Steel", 7.85), ("Brass", 8.50), ("Titanium", 4.51), ("Wood (oak)", 0.75)];

/// mass of a solid of `volume` cubic `unit` of `density` g/cm³
pub fn weight_grams(volume: f64, unit: &str, density: f64) -> f64 {
    volume.abs() * (to_mm(unit) / 10.0).powi(3) * density
}
