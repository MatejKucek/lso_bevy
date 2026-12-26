use super::flow::{self, Side, Target};
use super::grid::{self, Bits, CHUNK, Shape};
use super::{NavMap, path};
use bevy::math::{IVec2, Vec2, ivec2, vec2};

fn map(shapes: &[Shape]) -> NavMap {
    NavMap::build(IVec2::splat(3), |at| ground(at, shapes))
}

fn ground(at: IVec2, shapes: &[Shape]) -> Option<Box<Bits>> {
    let mut bits = None;
    for shape in shapes {
        shape.stamp(at, &mut bits);
    }
    bits
}

fn wall(x: f32, from: f32, to: f32) -> Shape {
    Shape::Box {
        middle: vec2(x, (from + to) * 0.5),
        half: vec2(2.0, (to - from) * 0.5),
        angle: 0.0,
    }
}

/// Walks along the steps of a path the way a unit does and returns the length, or where it hits something.
fn walk(map: &NavMap, start: Vec2, goal: Vec2) -> Result<f32, Vec2> {
    let steps = path::find(map, start, goal, &mut Default::default()).expect("a path");
    let mut scratch = flow::Scratch::default();
    let mut at = start;
    let mut length = 0.0;
    for step in &steps {
        let key = if step.side == Side::Goal {
            super::service::goal_key(map, step.chunk, step.label, goal, true)
        } else {
            super::service::exit_key(map, step)
        };
        let field = flow::flood(map.chunk(step.chunk), key.target, &mut scratch);
        for _ in 0..4000 {
            let Some((chunk, cell)) = map.locate(at) else {
                return Err(at);
            };
            if chunk != step.chunk {
                break;
            }
            if step.side == Side::Goal && at.distance(goal) < 1.5 {
                return Ok(length);
            }
            let next = at + flow::decode(field.dirs[cell]) * 0.5;
            if map.blocked(next) || next == at {
                return Err(at);
            }
            (at, length) = (next, length + 0.5);
        }
    }
    Err(at)
}

#[test]
fn walls_divide_the_map() {
    let closed = map(&[wall(200.0, -5.0, 400.0)]);
    assert_ne!(
        closed.region(vec2(10.0, 10.0)),
        closed.region(vec2(300.0, 10.0))
    );
    assert!(
        path::find(
            &closed,
            vec2(10.0, 10.0),
            vec2(300.0, 10.0),
            &mut Default::default()
        )
        .is_none()
    );

    let gap = map(&[wall(200.0, -5.0, 300.0), wall(200.0, 310.0, 400.0)]);
    assert_eq!(gap.region(vec2(10.0, 10.0)), gap.region(vec2(300.0, 10.0)));
}

#[test]
fn a_shape_blocks_exactly_what_it_covers() {
    let map = map(&[Shape::Box {
        middle: vec2(50.0, 50.0),
        half: vec2(4.0, 3.0),
        angle: 0.0,
    }]);
    for y in 40..60 {
        for x in 40..60 {
            let inside = (46..54).contains(&x) && (47..53).contains(&y);
            assert_eq!(map.blocked_cell(ivec2(x, y)), inside, "{x} {y}");
        }
    }
}

#[test]
fn paths_lead_around_walls_without_touching_them() {
    let shapes = [
        wall(100.0, -5.0, 300.0),
        wall(200.0, 60.0, 400.0),
        Shape::Circle {
            middle: vec2(150.0, 180.0),
            radius: 30.0,
        },
        Shape::Polygon(vec![
            vec2(250.0, 200.0),
            vec2(330.0, 230.0),
            vec2(260.0, 300.0),
        ]),
    ];
    let map = map(&shapes);
    let (start, goal) = (vec2(20.0, 20.0), vec2(350.0, 350.0));
    let length = walk(&map, start, goal).unwrap_or_else(|at| panic!("stopped at {at}"));
    // Down to the first gap, up to the second one, and down again.
    let corners = [start, vec2(100.0, 302.0), vec2(200.0, 58.0), goal];
    let best: f32 = corners.windows(2).map(|w| w[0].distance(w[1])).sum();
    assert!(length < best * 1.12, "{length} instead of {best}");
}

#[test]
fn open_ground_is_crossed_in_a_straight_line() {
    let map = map(&[]);
    let (start, goal) = (vec2(10.0, 300.0), vec2(370.0, 40.0));
    let length = walk(&map, start, goal).unwrap();
    assert!(length < start.distance(goal) * 1.03, "{length}");
}

#[test]
fn an_edit_gives_the_same_map_as_a_new_build() {
    let before = [wall(200.0, -5.0, 400.0)];
    let after = [wall(200.0, -5.0, 100.0), wall(200.0, 140.0, 400.0)];
    let old = map(&before);
    let edited = old.edited(vec2(198.0, 100.0), vec2(202.0, 140.0), |at| {
        ground(at, &after)
    });
    let edited = edited.expect("something has changed");
    let new = map(&after);
    let size = CHUNK * 3;
    for y in 0..size {
        for x in 0..size {
            let p = vec2(x as f32 + 0.5, y as f32 + 0.5);
            assert_eq!(edited.blocked(p), new.blocked(p), "{p}");
            assert_eq!(edited.region(p), new.region(p), "{p}");
        }
    }
    // Whoever still holds the old map sees no change.
    assert!(old.blocked(vec2(200.0, 120.0)));
    assert_eq!(edited.portal_count(), new.portal_count());
}

#[test]
fn sight_lines_stop_at_walls() {
    let map = map(&[wall(200.0, 100.0, 200.0)]);
    assert!(!map.clear(vec2(150.0, 150.0), vec2(250.0, 150.0)));
    assert!(map.clear(vec2(150.0, 90.0), vec2(250.0, 95.0)));
    assert!(!map.clear(vec2(190.0, 90.0), vec2(210.0, 120.0)));
    assert!(!map.clear(vec2(5.0, 5.0), vec2(-5.0, 5.0)));
}

#[test]
fn the_nearest_free_place_is_nearest() {
    let map = map(&[Shape::Box {
        middle: vec2(60.0, 60.0),
        half: vec2(20.0, 5.0),
        angle: 0.0,
    }]);
    let p = map.nearest_free(vec2(60.2, 63.0), None, 50).unwrap();
    assert_eq!(p, vec2(60.5, 65.5));
    assert!(map.nearest_free(vec2(60.0, 60.0), None, 3).is_none());
}

#[test]
fn every_free_cell_of_a_field_leads_to_its_exit() {
    let shapes = [
        Shape::Circle {
            middle: vec2(60.0, 60.0),
            radius: 25.0,
        },
        Shape::Box {
            middle: vec2(100.0, 40.0),
            half: vec2(3.0, 40.0),
            angle: 0.4,
        },
    ];
    let map = map(&shapes);
    let target = Target {
        side: Side::Right,
        lo: 70,
        hi: 110,
        toward: (200, 90),
    };
    let field = flow::flood(map.chunk(0), target, &mut flow::Scratch::default());
    for cell in (0..grid::CELLS).step_by(7) {
        if map.chunk(0).label(cell) != map.chunk(0).label(grid::index(127, 90)) {
            continue;
        }
        let mut at = vec2(
            (cell as i32 % CHUNK) as f32 + 0.5,
            (cell as i32 / CHUNK) as f32 + 0.5,
        );
        let start = at;
        let mut left = 2000;
        while at.x < CHUNK as f32 {
            let (chunk, here) = map.locate(at).unwrap();
            assert_eq!(chunk, 0, "left over the wrong side from {start}");
            at += flow::decode(field.dirs[here]) * 0.4;
            left -= 1;
            assert!(left > 0 && !map.blocked(at), "stuck at {at} from {start}");
        }
        assert!((70.0..110.0).contains(&at.y), "left at {at} from {start}");
    }
}

/// Openings that are only looked for around the changed chunks are the same, in the same order, as if all had been
/// looked for.
#[test]
fn a_changed_map_is_linked_like_a_new_one() {
    let shape = |x: f32, y: f32, w: f32, h: f32| Shape::Box {
        middle: vec2(x, y),
        half: vec2(w, h),
        angle: 0.3,
    };
    // Walls in a corner chunk, across a border, and along the right edge of the map.
    let steps = [
        shape(128.0, 60.0, 3.0, 50.0),
        shape(200.0, 256.0, 90.0, 4.0),
        shape(380.0, 200.0, 3.0, 90.0),
        shape(20.0, 20.0, 9.0, 9.0),
    ];
    // All at once, too, with two places in the same chunk.
    let places = [0, 1, 2, 3, 3].map(|i: usize| steps[i].bounds());
    let open = map(&[]);
    let at_once = open.edited_at(&places, |at, _| ground(at, &steps));
    let at_once = at_once.expect("a change");
    let fresh = map(&steps);
    assert_eq!(at_once.portal_count(), fresh.portal_count());
    for y in (0..384).step_by(3) {
        for x in (0..384).step_by(3) {
            let p = vec2(x as f32 + 0.5, y as f32 + 0.5);
            assert_eq!(at_once.region(p), fresh.region(p), "at {p}");
        }
    }
    let mut shapes: Vec<Shape> = Vec::new();
    let mut map = map(&shapes);
    for step in steps {
        let (min, max) = step.bounds();
        shapes.push(step);
        map = map
            .edited(min, max, |at| ground(at, &shapes))
            .expect("a change");
        let fresh = NavMap::build(IVec2::splat(3), |at| ground(at, &shapes));
        let list = |map: &NavMap| format!("{:?}", map.portals().collect::<Vec<_>>());
        assert_eq!(list(&map), list(&fresh));
        for y in (0..384).step_by(3) {
            for x in (0..384).step_by(3) {
                let p = vec2(x as f32 + 0.5, y as f32 + 0.5);
                assert_eq!(map.region(p), fresh.region(p), "at {p}");
            }
        }
    }
}
