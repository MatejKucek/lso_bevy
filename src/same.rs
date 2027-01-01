//! Sines, powers and angles that come out the same on every machine, to the last bit.
//!
//! Those of `f32` and of `Vec2` ask the library of the system, and that of another Windows, or on another processor,
//! may round the last bit the other way. That is enough for two machines to play another match (see
//! `docs/parts/record.md`). These here are part of the program. Everything in `sim` and `nav` has to take them, and a
//! test sees to that. Sums, products, square roots and rounding to whole numbers are exact everywhere.

use bevy::math::Vec2;

pub trait Same {
    fn same_sin(self) -> f32;
    fn same_cos(self) -> f32;
    fn same_sin_cos(self) -> (f32, f32);
    fn same_tan(self) -> f32;
    fn same_asin(self) -> f32;
    fn same_atan(self) -> f32;
    fn same_atan2(self, x: f32) -> f32;
    fn same_exp(self) -> f32;
    fn same_ln(self) -> f32;
    fn same_powf(self, power: f32) -> f32;
    fn same_hypot(self, other: f32) -> f32;
}

impl Same for f32 {
    fn same_sin(self) -> f32 {
        libm::sinf(self)
    }

    fn same_cos(self) -> f32 {
        libm::cosf(self)
    }

    fn same_sin_cos(self) -> (f32, f32) {
        libm::sincosf(self)
    }

    fn same_tan(self) -> f32 {
        libm::tanf(self)
    }

    fn same_asin(self) -> f32 {
        libm::asinf(self)
    }

    fn same_atan(self) -> f32 {
        libm::atanf(self)
    }

    fn same_atan2(self, x: f32) -> f32 {
        libm::atan2f(self, x)
    }

    fn same_exp(self) -> f32 {
        libm::expf(self)
    }

    fn same_ln(self) -> f32 {
        libm::logf(self)
    }

    fn same_powf(self, power: f32) -> f32 {
        libm::powf(self, power)
    }

    fn same_hypot(self, other: f32) -> f32 {
        libm::hypotf(self, other)
    }
}

pub trait SameAngle {
    /// Its direction, from the x axis on.
    fn same_to_angle(self) -> f32;
}

impl SameAngle for Vec2 {
    fn same_to_angle(self) -> f32 {
        self.y.same_atan2(self.x)
    }
}

/// The way of length 1 in this direction.
pub fn from_angle(angle: f32) -> Vec2 {
    let (sin, cos) = angle.same_sin_cos();
    Vec2::new(cos, sin)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// What asks the library of the system, in `f32` and in the types of `glam`.
    const OTHERS: [&str; 43] = [
        ".sin()",
        ".cos()",
        ".sin_cos()",
        ".tan()",
        ".asin()",
        ".acos()",
        ".atan()",
        ".atan2(",
        ".sinh()",
        ".cosh()",
        ".tanh()",
        ".exp()",
        ".exp2()",
        ".exp_m1()",
        ".ln()",
        ".ln_1p()",
        ".log(",
        ".log2()",
        ".log10()",
        ".powf(",
        ".cbrt()",
        ".hypot(",
        "::from_angle",
        ".to_angle()",
        ".rotate_angle(",
        ".rotate_towards(",
        ".slerp(",
        "::from_rotation_",
        "::from_axis_angle(",
        "::from_euler(",
        "::to_angle",
        // By name, such as for `map`.
        "f32::sin",
        "f32::cos",
        "f32::tan",
        "f32::asin",
        "f32::acos",
        "f32::atan",
        "f32::exp",
        "f32::ln",
        "f32::log",
        "f32::powf",
        "f32::cbrt",
        "f32::hypot",
    ];

    fn look(folder: &Path, found: &mut Vec<String>) -> usize {
        let mut files = 0;
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files += look(&path, found);
                continue;
            }
            files += 1;
            let text = std::fs::read_to_string(&path).unwrap();
            for (i, line) in text.lines().enumerate() {
                let line = line.replace("same::from_angle", "");
                if OTHERS.iter().any(|o| line.contains(o)) {
                    found.push(format!("{}:{}: {}", path.display(), i + 1, line.trim()));
                }
            }
        }
        files
    }

    #[test]
    fn the_match_never_asks_the_system() {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut found = Vec::new();
        let files: usize = ["sim", "nav"]
            .iter()
            .map(|f| look(&source.join(f), &mut found))
            .sum();
        assert!(files > 80, "only {files} files");
        assert!(
            found.is_empty(),
            "take those of `same` here:\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn they_are_as_good_as_those_of_the_system() {
        for i in -2000..2000 {
            let x = i as f32 * 0.01;
            let near =
                |a: f32, b: f32| assert!((a - b).abs() <= 1e-6 * b.abs().max(1.0), "{x}: {a} {b}");
            near(x.same_sin(), x.sin());
            near(x.same_cos(), x.cos());
            near((x * 0.05).same_asin(), (x * 0.05).asin());
            near(x.same_atan(), x.atan());
            near((x * 0.07).same_tan(), (x * 0.07).tan());
            near((x * 0.2).same_exp(), (x * 0.2).exp());
            near((x.abs() + 0.01).same_ln(), (x.abs() + 0.01).ln());
            near(x.abs().same_powf(1.35), x.abs().powf(1.35));
            near(x.same_hypot(3.0), x.hypot(3.0));
            near(
                Vec2::new(x, 1.7).same_to_angle(),
                Vec2::new(x, 1.7).to_angle(),
            );
            assert!(from_angle(x).distance(Vec2::from_angle(x)) < 1e-6);
        }
    }
}
