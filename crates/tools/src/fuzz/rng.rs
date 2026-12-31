//! The fuzzer's numbers: one stream from a seed, the same on every machine.

pub struct Rng(u64);

impl Rng {
    /// The stream of program `index` of a run: a run is the same programs
    /// however many workers make them.
    pub fn of(seed: u64, index: u64) -> Rng {
        let mut rng = Rng(seed ^ index.wrapping_mul(0x9e3779b97f4a7c15) ^ 0x5851f42d4c957f2d);
        rng.draw();
        rng.draw();
        rng
    }

    /// (splitmix64)
    pub fn draw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }

    /// A number below `n`, which is above 0.
    pub fn below(&mut self, n: usize) -> usize {
        (self.draw() % n as u64) as usize
    }

    /// From `lo` to `hi`, both among them.
    pub fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.draw() % (hi - lo + 1) as u64) as i64
    }

    /// True `percent` times in a hundred.
    pub fn chance(&mut self, percent: u32) -> bool {
        self.draw() % 100 < percent as u64
    }

    pub fn pick<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.below(of.len())]
    }

    /// The index of a weight, as likely as the weight is large.
    pub fn weighted(&mut self, weights: &[u32]) -> usize {
        let total: u32 = weights.iter().sum();
        let mut at = (self.draw() % total as u64) as u32;
        for (i, w) in weights.iter().enumerate() {
            if at < *w {
                return i;
            }
            at -= w;
        }
        weights.len() - 1
    }
}

/// One of several texts, each as likely: only the one that is chosen is
/// written.
macro_rules! one {
    ($g:ident, $($text:expr),+ $(,)?) => {{
        type Writes<'a> = &'a dyn Fn(&mut Gen) -> String;
        let ways: &[Writes] = &[$(&|#[allow(unused_variables)] $g: &mut Gen| String::from($text)),+];
        let at = $g.rng.below(ways.len());
        ways[at]($g)
    }};
}
pub(super) use one;
