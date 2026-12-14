use super::*;

fn summary(message: &EncodedMessage) -> String {
    message
        .steps
        .iter()
        .map(|step| match step {
            EncodedStep::Sound(name) if name.ends_with("dot.wav") => ".".to_string(),
            EncodedStep::Sound(_) => "-".to_string(),
            EncodedStep::Pause(duration) => format!("[{}]", duration.as_millis()),
        })
        .collect()
}

#[test]
fn morse_spaces_letters_and_words_and_skips_unplayable_characters() {
    let morse: TtsEncodingDef = serde_json::from_str(TtsEncodingDef::DEFAULTS[0]).unwrap();
    let message = morse.encode("", "a !é 1").unwrap();
    assert_eq!(
        summary(&message),
        ".[125]-[875].[125]-[125]-[125]-[125]-[875]"
    );
    assert_eq!(message.hint.chars().count(), 4);
    assert_eq!(message.hint.chars().nth(1), Some(' '));
    assert!(message.hint.chars().all(|c| matches!(c, '.' | '-' | ' ')));
    assert_eq!(message.repeat_pause, Duration::from_secs(1));
}
