//! The maps and sets of the compiler: those of `std` and `indexmap` with a
//! fast hash in place of SipHash. Most keys are a node's id, an offset, an
//! address or a short name, and nothing here hashes what an attacker picks to
//! collide, so the multiply-and-rotate hash of rustc (`rustc-hash`) does.
//!
//! No order depends on the hash: what is iterated is an `IndexMap` or an
//! `IndexSet` (insertion order), as `crates/PORTING.md` asks.
//!
//! A map of these types is made with `default()`, not `new()`. The maps other
//! crates build and hand in (`loader::LoadResult::modules`, the modules of
//! `typecheck_program`) keep the standard hasher.

use std::hash::{BuildHasherDefault, Hasher};

const K: u64 = 0xf135_7aea_2e62_a9c5;

#[derive(Default, Clone, Copy)]
pub struct FastHasher {
    hash: u64,
}

impl FastHasher {
    #[inline]
    fn add(&mut self, word: u64) {
        self.hash = self.hash.wrapping_add(word).wrapping_mul(K);
    }
}

impl Hasher for FastHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for chunk in &mut chunks {
            self.add(u64::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7]]));
        }
        let rest = chunks.remainder();
        if !rest.is_empty() {
            let mut word = [0u8; 8];
            word[..rest.len()].copy_from_slice(rest);
            self.add(u64::from_le_bytes(word));
        }
        // The length, so that "a" and "a\0" differ
        self.add(bytes.len() as u64);
    }
    #[inline]
    fn write_u8(&mut self, n: u8) {
        self.add(n as u64);
    }
    #[inline]
    fn write_u16(&mut self, n: u16) {
        self.add(n as u64);
    }
    #[inline]
    fn write_u32(&mut self, n: u32) {
        self.add(n as u64);
    }
    #[inline]
    fn write_u64(&mut self, n: u64) {
        self.add(n);
    }
    #[inline]
    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }
    #[inline]
    fn finish(&self) -> u64 {
        // The high bits are the well mixed ones; the tables read the low ones
        self.hash.rotate_left(26)
    }
}

pub type BuildFast = BuildHasherDefault<FastHasher>;

pub type HashMap<K, V> = std::collections::HashMap<K, V, BuildFast>;
pub type HashSet<T> = std::collections::HashSet<T, BuildFast>;
pub type IndexMap<K, V> = indexmap::IndexMap<K, V, BuildFast>;
pub type IndexSet<T> = indexmap::IndexSet<T, BuildFast>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spreads() {
        // Addresses 16 apart, small numbers and short names fill a table
        // without piling up: no two of a few thousand share a hash.
        let mut seen = std::collections::HashSet::new();
        for i in 0..4096u64 {
            let mut h = FastHasher::default();
            h.write_usize((0x7f00_0000_0000 + i * 16) as usize);
            assert!(seen.insert(h.finish()));
            let mut h = FastHasher::default();
            h.write_u32(i as u32);
            assert!(seen.insert(h.finish()));
            let mut h = FastHasher::default();
            h.write(format!("name_{i}").as_bytes());
            h.write_u8(0xff);
            assert!(seen.insert(h.finish()));
        }
        let mut map: HashMap<&str, u32> = HashMap::default();
        map.insert("a", 1);
        assert_eq!(map.get("a"), Some(&1));
    }
}
