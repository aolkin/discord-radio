use super::*;

fn message(index: u64, unix_ms: u64, columns: &[Column]) -> Vec<u8> {
    let mut message = [index.to_le_bytes(), unix_ms.to_le_bytes()].concat();
    message.extend(columns.iter().flatten().map(|&peak| peak as u8));
    message
}

#[test]
fn column_holds_each_channels_peaks() {
    let chunk = [[0.5, -0.25].into(), [-1.0, 1.0].into(), [0.0, 0.0].into()];
    assert_eq!(column(&chunk), [-127, 64, -32, 127]);
}

#[test]
fn messages_split_at_pauses_and_resume_where_the_reader_stopped() {
    let mut history = WaveformHistory::default();
    let mut next = 0;
    history.push([1; 4], 1000);
    // Late by no more than PAUSE_MS, so the column keeps the regular spacing.
    history.push([2; 4], 1000 + COLUMN_MS + PAUSE_MS);
    history.push([3; 4], 5000);
    assert_eq!(
        history.messages_since(&mut next),
        [
            message(0, 1000, &[[1; 4], [2; 4]]),
            message(2, 5000, &[[3; 4]]),
        ]
    );
    assert!(history.messages_since(&mut next).is_empty());

    history.push([4; 4], 5000 + COLUMN_MS);
    assert_eq!(
        history.messages_since(&mut next),
        [message(3, 5000 + COLUMN_MS, &[[4; 4]])]
    );
}

#[test]
fn full_history_drops_the_oldest_columns_and_keeps_their_times() {
    let mut history = WaveformHistory::default();
    for index in 0..CAPACITY as u64 + 2 {
        history.push([0; 4], index * COLUMN_MS);
    }
    let messages = history.messages_since(&mut 0);
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].len(), 16 + CAPACITY * 4);
    assert_eq!(messages[0][..16], message(2, 2 * COLUMN_MS, &[]));
}
