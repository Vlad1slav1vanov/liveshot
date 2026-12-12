use super::{BTreeMap, Sample};
pub(super) fn matching_sample<'a>(
    samples: &'a [Sample],
    samples_by_tag: &BTreeMap<usize, &'a Sample>,
    tag: usize,
    point: (f32, f32),
    ticks: u64,
    period: u64,
) -> Option<&'a Sample> {
    if let Some(sample) = samples_by_tag.get(&tag) {
        return Some(sample);
    }

    let arrived = samples.partition_point(|sample| sample.ticks <= ticks);
    samples[..arrived]
        .iter()
        .rev()
        .take_while(|sample| ticks.saturating_sub(sample.ticks) < period * 2)
        .find(|sample| {
            sample
                .point
                .is_some_and(|(x, y)| (x as f32, y as f32) == point)
        })
}
