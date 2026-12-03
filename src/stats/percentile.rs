//! Streaming nearest-rank P95 for one SQL pattern, measured in microseconds.

use std::collections::BTreeMap;

pub(super) const EXACT_LIMIT: usize = 100;
const FRACTION_BITS: u32 = 7;

#[derive(Debug, Default)]
pub(super) struct P95 {
    count: u64,
    samples: Samples,
}

#[derive(Debug)]
enum Samples {
    Exact(Vec<f64>),
    Histogram(BTreeMap<i32, Bucket>),
}

impl Default for Samples {
    fn default() -> Self {
        Self::Exact(Vec::new())
    }
}

#[derive(Debug, Default)]
struct Bucket {
    count: u64,
    max: f64,
}

impl P95 {
    /// Observations must be finite and nonnegative.
    pub(super) fn observe(&mut self, us: f64) {
        debug_assert!(us.is_finite() && us >= 0.0);
        self.count += 1;
        match &mut self.samples {
            Samples::Exact(values) if values.len() < EXACT_LIMIT => values.push(us),
            Samples::Exact(values) => {
                let mut bins = BTreeMap::new();
                for &previous in values.iter() {
                    record_in_bin(&mut bins, previous);
                }
                record_in_bin(&mut bins, us);
                self.samples = Samples::Histogram(bins);
            }
            Samples::Histogram(bins) => record_in_bin(bins, us),
        }
    }

    pub(super) fn finish(self) -> Option<f64> {
        if self.count == 0 {
            return None;
        }
        // ceil(0.95 * n), without floating-point rounding or multiplication overflow.
        let mut rank = self.count - self.count / 20;
        match self.samples {
            Samples::Exact(mut values) => {
                let index = usize::try_from(rank - 1).expect("at most 100 exact samples");
                let (_, value, _) = values.select_nth_unstable_by(index, f64::total_cmp);
                Some(*value)
            }
            Samples::Histogram(bins) => {
                for bin in bins.into_values() {
                    if rank <= bin.count {
                        return Some(bin.max);
                    }
                    rank -= bin.count;
                }
                unreachable!("bin counts sum to the number of observations")
            }
        }
    }
}

fn record_in_bin(bins: &mut BTreeMap<i32, Bucket>, us: f64) {
    let bin = bins.entry(bin_key(us)).or_default();
    bin.count += 1;
    bin.max = bin.max.max(us);
}

/// Split each power-of-two interval into 128 equal-width bins. The largest
/// value in a bin is less than 1 + 1/128 times any positive value in that bin.
fn bin_key(us: f64) -> i32 {
    if us == 0.0 {
        return i32::MIN;
    }
    // Normalize subnormals before extracting their significand prefix so they
    // have the same relative error bound as normal numbers.
    let (normal, offset) = if us.is_subnormal() {
        (us * 4_503_599_627_370_496.0, 52 << FRACTION_BITS) // scale by 2^52
    } else {
        (us, 0)
    };
    let prefix = normal.to_bits() >> (52 - FRACTION_BITS);
    i32::try_from(prefix).expect("f64 exponent and seven fraction bits fit in i32") - offset
}

#[cfg(test)]
#[path = "../../tests/unit/stats/percentile.rs"]
mod tests;
