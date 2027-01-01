//! The obstacle course of the C# benchmark (`ObstacleCourse.cs`), 10 × 10 km: pond, slab, wedge, maze, spiral
//! and a small town. Same shapes in the same places, so that both versions can be measured on it.

use crate::nav::Shape;
use crate::same::SameAngle;
use bevy::math::{Vec2, vec2};
use std::f32::consts::FRAC_PI_4;

pub const SPIRAL: Vec2 = Vec2::new(7000.0, 7000.0);

pub fn shapes() -> Vec<Shape> {
    let slab = |middle, half, angle| Shape::Box {
        middle,
        half,
        angle,
    };
    let mut list = vec![
        Shape::Circle {
            middle: vec2(2000.0, 2000.0),
            radius: 350.0,
        },
        slab(vec2(5000.0, 5000.0), vec2(800.0, 120.0), FRAC_PI_4),
        Shape::Polygon(vec![
            vec2(7500.0, 3000.0),
            vec2(8200.0, 3800.0),
            vec2(7200.0, 3900.0),
        ]),
    ];

    // Maze: five rows, the gap changes sides from row to row.
    let (at, cell, wall) = (vec2(3000.0, 6000.0), 220.0, 30.0);
    let (w, h, thin) = (5.0 * cell, 5.0 * cell, wall * 0.5);
    list.push(slab(at + vec2(0.0, h * 0.5), vec2(thin, h * 0.5), 0.0));
    list.push(slab(at + vec2(w, h * 0.5), vec2(thin, h * 0.5), 0.0));
    for r in 1..5 {
        let long = w - cell;
        let x = if r % 2 == 1 {
            long * 0.5
        } else {
            cell + long * 0.5
        };
        list.push(slab(
            at + vec2(x, r as f32 * cell),
            vec2(long * 0.5, thin),
            0.0,
        ));
    }

    // Spiral of ten arms.
    let mut p = SPIRAL;
    let mut length = 1.0;
    for arm in 0..10 {
        let way = [Vec2::X, -Vec2::Y, -Vec2::X, Vec2::Y][arm % 4];
        let q = p + way * length * 120.0;
        let half = vec2((q - p).length() * 0.5 + 15.0, 15.0);
        list.push(slab((p + q) * 0.5, half, way.same_to_angle()));
        p = q;
        if arm % 2 == 1 {
            length += 1.0;
        }
    }

    // Town of blocks with a square in the middle, and scattered buildings beside it.
    let at = vec2(800.0, 3700.0);
    let (house, street) = (180.0, 90.0);
    let pitch = house + street;
    for r in 0..5 {
        for c in 0..5 {
            if (r, c) != (2, 2) {
                let corner = at + vec2(c as f32, r as f32) * pitch;
                list.push(slab(corner + house * 0.5, Vec2::splat(house * 0.5), 0.0));
            }
        }
    }
    let (wide, half) = (5.0 * pitch - street, street * 0.5);
    list.push(slab(at + vec2(pitch - half, -half), Vec2::splat(half), 0.0));
    list.push(slab(
        at + vec2(wide + half, 4.0 * pitch - half),
        Vec2::splat(half),
        0.0,
    ));
    let at = at + vec2(wide + 400.0, 0.0);
    for (x, y, hx, hy, angle) in [
        (200.0, 200.0, 160.0, 70.0, 0.45),
        (520.0, 320.0, 120.0, 90.0, -0.60),
        (300.0, 560.0, 200.0, 60.0, 1.10),
        (640.0, 700.0, 90.0, 140.0, 0.30),
    ] {
        list.push(slab(at + vec2(x, y), vec2(hx, hy), angle));
    }
    for corners in [
        &[
            (120.0, 820.0),
            (360.0, 760.0),
            (460.0, 980.0),
            (280.0, 1140.0),
            (60.0, 1000.0),
        ][..],
        &[
            (560.0, 900.0),
            (820.0, 980.0),
            (740.0, 1200.0),
            (520.0, 1120.0),
        ],
        &[(780.0, 360.0), (980.0, 520.0), (700.0, 600.0)],
    ] {
        list.push(Shape::Polygon(
            corners.iter().map(|(x, y)| at + vec2(*x, *y)).collect(),
        ));
    }
    list
}
