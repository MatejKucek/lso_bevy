//! Lines around areas: where a number that is known at the corners of a grid crosses zero (marching squares).

use bevy::math::{IVec2, Vec2, ivec2};

pub struct Field {
    origin: Vec2,
    cell: f32,
    /// Corners along x and y.
    size: IVec2,
    values: Vec<f32>,
}

/// Most corners of a field that is made for circles.
const MOST: f32 = 90_000.0;

impl Field {
    pub fn new(origin: Vec2, cell: f32, size: IVec2, values: Vec<f32>) -> Self {
        Self {
            origin,
            cell,
            size,
            values,
        }
    }

    /// How deep each corner lies within the nearest edge of any of these circles; below zero outside of all.
    pub fn of_circles(circles: &[(Vec2, f32)]) -> Option<Self> {
        let least = circles.iter().map(|c| c.1).fold(f32::MAX, f32::min);
        let lo = circles.iter().map(|c| c.0 - c.1).reduce(Vec2::min)?;
        let hi = circles.iter().map(|c| c.0 + c.1).reduce(Vec2::max)?;
        let all = hi - lo;
        // Fine enough for the smallest circle, if that does not take too many corners.
        let cell = (least / 14.0).max((all.x * all.y / MOST).sqrt()).max(2.0);
        let origin = lo - cell * 1.5;
        let size = (all / cell).as_ivec2() + 5;
        let mut field = Self::new(origin, cell, size, vec![-cell; (size.x * size.y) as usize]);
        for (at, radius) in circles {
            field.add(*at, *radius);
        }
        Some(field)
    }

    fn add(&mut self, at: Vec2, radius: f32) {
        let middle = (at - self.origin) / self.cell;
        let radius = radius / self.cell;
        let lo = (middle - radius - 1.0).floor().as_ivec2().max(IVec2::ZERO);
        let hi = (middle + radius + 1.0).ceil().as_ivec2().min(self.size - 1);
        for y in lo.y..=hi.y {
            let row = &mut self.values[(y * self.size.x) as usize..][..self.size.x as usize];
            let dy = y as f32 - middle.y;
            for x in lo.x..=hi.x {
                let dx = x as f32 - middle.x;
                let deep = radius - (dx * dx + dy * dy).sqrt();
                let value = &mut row[x as usize];
                *value = value.max(deep * self.cell);
            }
        }
    }

    /// Calls `line` for each piece of the line at zero. Pieces that follow each other share an end.
    pub fn trace(&self, mut line: impl FnMut(Vec2, Vec2)) {
        let at = |x: i32, y: i32| self.values[(y * self.size.x + x) as usize];
        for y in 0..self.size.y - 1 {
            for x in 0..self.size.x - 1 {
                let v = [at(x, y), at(x + 1, y), at(x + 1, y + 1), at(x, y + 1)];
                let inside = v.iter().filter(|v| **v > 0.0).count();
                if inside == 0 || inside == 4 {
                    continue;
                }
                const CORNERS: [IVec2; 4] = [ivec2(0, 0), ivec2(1, 0), ivec2(1, 1), ivec2(0, 1)];
                let mut ends = [Vec2::ZERO; 4];
                let mut count = 0;
                for i in 0..4 {
                    let j = (i + 1) % 4;
                    if (v[i] > 0.0) != (v[j] > 0.0) {
                        let share = v[i] / (v[i] - v[j]);
                        let (a, b) = (CORNERS[i].as_vec2(), CORNERS[j].as_vec2());
                        let p = ivec2(x, y).as_vec2() + a.lerp(b, share);
                        ends[count] = self.origin + p * self.cell;
                        count += 1;
                    }
                }
                line(ends[0], ends[1]);
                if count == 4 {
                    line(ends[2], ends[3]);
                }
            }
        }
    }
}

/// Circles on top of each other become one, so that a crowd costs no more than a few.
pub fn thinned(circles: &mut Vec<(Vec2, f32)>) {
    let key = |c: &(Vec2, f32)| {
        let step = (c.1 / 20.0).max(4.0);
        let cell = (c.0 / step).round().as_ivec2();
        (c.1.to_bits(), cell.x, cell.y)
    };
    circles.sort_unstable_by_key(key);
    circles.dedup_by_key(|c| key(c));
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::vec2;

    fn length(circles: &[(Vec2, f32)]) -> f32 {
        let mut sum = 0.0;
        Field::of_circles(circles)
            .unwrap()
            .trace(|a, b| sum += a.distance(b));
        sum
    }

    #[test]
    fn a_circle_is_as_long_as_it_should_be() {
        let circle = (vec2(500.0, 300.0), 100.0);
        assert!((length(&[circle]) - std::f32::consts::TAU * 100.0).abs() < 4.0);
        // One inside the other does not show, two apart both do.
        let inner = (vec2(520.0, 300.0), 40.0);
        assert!((length(&[circle, inner]) - length(&[circle])).abs() < 6.0);
        let other = (vec2(900.0, 300.0), 100.0);
        assert!((length(&[circle, other]) - 2.0 * length(&[circle])).abs() < 12.0);
    }

    #[test]
    fn a_crowd_becomes_a_few() {
        let mut crowd: Vec<(Vec2, f32)> = (0..10_000)
            .map(|i| (vec2((i % 100) as f32, (i / 100) as f32) * 0.5, 400.0))
            .collect();
        thinned(&mut crowd);
        assert!(crowd.len() < 20, "{}", crowd.len());
    }
}
