use super::*;

fn p95(samples: impl IntoIterator<Item = f64>) -> Option<f64> {
    let mut p95 = P95::default();
    for sample in samples {
        p95.observe(sample);
    }
    p95.finish()
}

#[test]
fn exact_nearest_rank_through_one_hundred_samples() {
    assert_eq!(p95([]), None);
    for (n, expected) in [(1, 1), (19, 19), (20, 19), (21, 20), (100, 95)] {
        assert_eq!(p95((1..=n).rev().map(f64::from)), Some(f64::from(expected)));
    }
}

#[test]
fn transition_keeps_the_exact_samples_and_the_new_observation() {
    // At n = 101 the requested rank is 96. The 101st observation changes it.
    let first = std::iter::repeat_n(2.0, 95).chain(std::iter::repeat_n(10.0, 5));
    assert_eq!(p95(first.clone()), Some(2.0));
    assert_eq!(p95(first.chain([3.0])), Some(3.0));
}

#[test]
fn histogram_uses_the_observed_upper_bound() {
    let low = 32.0;
    // Immediately below the next bin (32 + 32/128).
    let high = 32.25_f64.next_down();
    let samples = std::iter::repeat_n(low, 96).chain(std::iter::repeat_n(high, 5));
    let estimate = p95(samples).unwrap();
    assert_eq!(estimate.total_cmp(&high), std::cmp::Ordering::Equal);
    assert!(estimate >= low && estimate < low * (1.0 + 1.0 / 128.0));
}

#[test]
fn tail_and_zero_counts_use_the_nearest_rank() {
    for (zeros, expected) in [(951, 0.0), (950, 0.0), (949, 50_000.0)] {
        let samples =
            std::iter::repeat_n(50_000.0, 1000 - zeros).chain(std::iter::repeat_n(0.0, zeros));
        assert_eq!(p95(samples), Some(expected));
    }
}

#[test]
fn repeating_a_value_uses_one_histogram_bin() {
    let mut dist = P95::default();
    for _ in 0..10_000 {
        dist.observe(0.125);
    }
    assert!(matches!(&dist.samples, Samples::Histogram(bins) if bins.len() == 1));
    assert_eq!(dist.finish(), Some(0.125));
}

#[test]
fn histogram_distinguishes_zero_subnormal_and_normal_ranges() {
    let smallest = f64::from_bits(1);
    let largest_subnormal = f64::MIN_POSITIVE.next_down();
    assert_eq!(bin_key(-0.0), bin_key(0.0));
    for pair in [
        0.0,
        smallest,
        smallest + smallest,
        largest_subnormal,
        f64::MIN_POSITIVE,
        f64::MAX,
    ]
    .windows(2)
    {
        assert!(bin_key(pair[0]) < bin_key(pair[1]));
    }
    let samples =
        std::iter::repeat_n(smallest, 96).chain(std::iter::repeat_n(largest_subnormal, 5));
    assert_eq!(p95(samples), Some(smallest));
}

#[test]
#[should_panic(expected = "bin counts sum")]
fn inconsistent_histogram_fails_instead_of_returning_an_invented_percentile() {
    let _ = super::P95 {
        count: 1,
        samples: super::Samples::Histogram(std::collections::BTreeMap::default()),
    }
    .finish();
}
