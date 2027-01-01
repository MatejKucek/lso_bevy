//! A rectangle on the ground that may be turned: footprints of buildings, runways, taxiways.

use crate::nav::Shape;
use crate::same::{self, SameAngle};
use bevy::math::Vec2;

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Frame {
    pub at: Vec2,
    pub half: Vec2,
    /// Of its long side, from +x.
    pub angle: f32,
}

impl Frame {
    /// A strip from one place to another.
    pub fn between(from: Vec2, to: Vec2, half_width: f32) -> Self {
        let way = to - from;
        Self {
            at: (from + to) * 0.5,
            half: Vec2::new(way.length() * 0.5, half_width),
            angle: if way == Vec2::ZERO {
                0.0
            } else {
                way.same_to_angle()
            },
        }
    }

    /// The place as seen from the middle, along the sides.
    pub fn inner(&self, p: Vec2) -> Vec2 {
        if self.angle == 0.0 {
            return p - self.at;
        }
        same::from_angle(-self.angle).rotate(p - self.at)
    }

    /// The opposite of `inner`.
    pub fn outer(&self, p: Vec2) -> Vec2 {
        if self.angle == 0.0 {
            return p + self.at;
        }
        same::from_angle(self.angle).rotate(p) + self.at
    }

    /// The nearest place that belongs to it.
    pub fn near(&self, p: Vec2) -> Vec2 {
        self.outer(self.inner(p).clamp(-self.half, self.half))
    }

    pub fn grown(self, by: f32) -> Self {
        Self {
            half: self.half + by,
            ..self
        }
    }

    pub fn shape(&self) -> Shape {
        Shape::Box {
            middle: self.at,
            half: self.half,
            angle: self.angle,
        }
    }

    /// The upright rectangle around it.
    pub fn bounds(&self) -> (Vec2, Vec2) {
        self.shape().bounds()
    }

    pub fn corners(&self) -> [Vec2; 4] {
        let h = self.half;
        [-h, Vec2::new(h.x, -h.y), h, Vec2::new(-h.x, h.y)].map(|c| self.outer(c))
    }

    /// Both cover some place. Touching is not enough.
    pub fn overlaps(&self, other: &Frame) -> bool {
        // Two rectangles are apart if a line along a side of one of them runs between them.
        let apart = |a: &Frame, b: &Frame| {
            let corners = b.corners().map(|c| a.inner(c));
            let least = corners.iter().fold(Vec2::MAX, |m, c| m.min(*c));
            let most = corners.iter().fold(Vec2::MIN, |m, c| m.max(*c));
            (least + 1e-3).cmpge(a.half).any() || (most - 1e-3).cmple(-a.half).any()
        };
        !apart(self, other) && !apart(other, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::vec2;
    use std::f32::consts::FRAC_PI_4;

    #[test]
    fn turned_rectangles_overlap_where_they_cover_each_other() {
        let long = Frame {
            at: vec2(0.0, 0.0),
            half: vec2(20.0, 2.0),
            angle: FRAC_PI_4,
        };
        let square = |x: f32, y: f32| Frame {
            at: vec2(x, y),
            half: Vec2::splat(4.0),
            angle: 0.0,
        };
        assert!(long.overlaps(&square(12.0, 12.0)));
        // Inside its upright bounds, but beside the strip.
        assert!(!long.overlaps(&square(12.0, -4.0)));
        assert!(!square(0.0, 0.0).overlaps(&square(8.0, 0.0)));
        let p = vec2(3.0, 5.0);
        assert!(long.outer(long.inner(p)).distance(p) < 1e-5);
        assert!((long.near(vec2(100.0, 100.0)).length() - 20.0).abs() < 2.1);
    }
}
