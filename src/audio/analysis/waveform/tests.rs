use super::*;

fn runs(history: &WaveformHistory, next: &mut u64) -> Vec<(u64, u64, Vec<Column>)> {
    history
        .runs_since(next)
        .map(|run| (run.index, run.unix_ms, run.columns.copied().collect()))
        .collect()
}

#[test]
fn column_holds_each_channels_peaks() {
    let chunk = [[0.5, -0.25].into(), [-1.0, 1.0].into(), [0.0, 0.0].into()];
    assert_eq!(column(&chunk), [-127, 64, -32, 127]);
}

#[test]
fn runs_split_at_pauses_and_resume_where_the_reader_stopped() {
    let mut history = WaveformHistory::default();
    let mut next = 0;
    history.push([1; 4], 1000);
    // Late by no more than PAUSE_MS, so the column keeps the regular spacing.
    history.push([2; 4], 1000 + COLUMN_MS + PAUSE_MS);
    history.push([3; 4], 5000);
    assert_eq!(
        runs(&history, &mut next),
        [(0, 1000, vec![[1; 4], [2; 4]]), (2, 5000, vec![[3; 4]]),]
    );
    assert!(runs(&history, &mut next).is_empty());

    history.push([4; 4], 5000 + COLUMN_MS);
    assert_eq!(
        runs(&history, &mut next),
        [(3, 5000 + COLUMN_MS, vec![[4; 4]])]
    );
}

#[test]
fn full_history_drops_the_oldest_columns_and_keeps_their_times() {
    let mut history = WaveformHistory::default();
    for index in 0..CAPACITY as u64 + 2 {
        history.push([0; 4], index * COLUMN_MS);
    }
    let runs = runs(&history, &mut 0);
    assert_eq!(runs.len(), 1);
    let (index, unix_ms, columns) = &runs[0];
    assert_eq!((*index, *unix_ms), (2, 2 * COLUMN_MS));
    assert_eq!(columns.len(), CAPACITY);
}
