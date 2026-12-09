//! Fixture product crate: depends on the seeded crates so the build compiles them.
use f11 as _;
use f12 as _;

pub fn all() -> usize {
    p01::f().len() + p02::f().len()
}
