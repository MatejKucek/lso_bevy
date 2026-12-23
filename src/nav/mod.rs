//! Getting many units across a large map: a search over the openings between chunks gives a route, a flow
//! field per chunk leads everybody who shares that route. Ports `Sim/Pathfinding` of the C# version.

pub mod flow;
pub mod grid;
pub mod path;
pub mod service;

pub use grid::{CHUNK, NavMap, Shape};
pub use service::Nav;

#[cfg(test)]
mod tests;
