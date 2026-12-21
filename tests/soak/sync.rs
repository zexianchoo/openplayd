//! Synthetic sink observations, not a media pipeline or a wall-clock soak.
use std::time::Duration;

const WARMUP: usize = 10;
const MEASURED: usize = 30 * 60;

// One slot per scheduled second, indexed by marker ID, not arrival order.
#[derive(Clone, Default)]
pub(super) struct Pair {
    pub flash: Option<Duration>,
    pub tone: Option<Duration>,
}

pub(super) struct Report {
    pub p95: Option<Duration>,
    pub missed: usize,
}

impl Report {
    pub fn passes(&self) -> bool {
        self.missed == 0 && self.p95.is_some_and(|p| p <= Duration::from_millis(80))
    }
}

pub(super) fn measure(markers: &[Pair]) -> Report {
    let mut differences: Vec<_> = markers
        .iter()
        .skip(WARMUP)
        .take(MEASURED)
        .filter_map(|pair| Some(pair.flash?.abs_diff(pair.tone?)))
        .collect();
    differences.sort_unstable();
    let rank = (differences.len() * 95).div_ceil(100);
    Report {
        p95: rank.checked_sub(1).map(|i| differences[i]),
        missed: MEASURED - differences.len(),
    }
}

fn synthetic_markers() -> Vec<Pair> {
    (0..WARMUP + MEASURED)
        .map(|second| {
            let at = Duration::from_secs(second as u64);
            Pair {
                flash: Some(at),
                tone: Some(at + Duration::from_millis(80)),
            }
        })
        .collect()
}

#[test]
fn clean_limit_is_inclusive_after_warmup() {
    let mut markers = synthetic_markers();
    markers[..WARMUP].fill(Pair::default());
    // The latest 5% have video behind audio instead of ahead.
    for pair in &mut markers[WARMUP + 1710..] {
        pair.flash = Some(pair.tone.unwrap() + Duration::from_millis(81));
    }
    let report = measure(&markers);
    assert_eq!(report.p95, Some(Duration::from_millis(80)));
    assert_eq!(report.missed, 0);
    assert!(report.passes());

    markers[WARMUP].flash = Some(markers[WARMUP].tone.unwrap() + Duration::from_millis(81));
    let report = measure(&markers);
    assert_eq!(report.p95, Some(Duration::from_millis(81)));
    assert!(!report.passes());
}

#[test]
fn missing_pairs_and_short_runs_cannot_pass_on_latency_alone() {
    let mut markers = synthetic_markers();
    markers[WARMUP].flash = None;
    markers[WARMUP + 1].tone = None;
    markers.pop();
    let report = measure(&markers);
    assert_eq!(report.p95, Some(Duration::from_millis(80)));
    assert_eq!(report.missed, 3);
    assert!(!report.passes());

    let empty = measure(&[]);
    assert_eq!(empty.p95, None);
    assert_eq!(empty.missed, MEASURED);
    assert!(!empty.passes());
}
