//! Keyed counter stream for slideshow shuffling, not cryptography.
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use yaw_core::slideshow::Random;

#[derive(Default)]
pub struct ShellRandom {
    keys: RandomState,
    counter: u64,
}

impl ShellRandom {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Random for ShellRandom {
    fn next_u64(&mut self) -> u64 {
        let value = self.keys.hash_one(self.counter);
        self.counter = self.counter.wrapping_add(1);
        value
    }
}
