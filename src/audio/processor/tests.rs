use super::*;

fn preset() -> SignalParameters {
    serde_json::from_str(include_str!("../default_presets/clear_signal.json")).unwrap()
}

fn gain_total(processor: &AudioProcessor) -> f32 {
    let frame = processor.transition_frame;
    processor.live_ramp.value_at(frame)
        + processor
            .outgoing
            .iter()
            .map(|o| o.ramp.value_at(frame))
            .sum::<f32>()
}

#[test]
fn overlapping_fades_keep_gains_summing_to_one_and_drop_finished_chains() {
    let mut processor = AudioProcessor::new(preset());
    let fade_frames = (SAMPLE_RATE / 10) as usize;

    processor.start_preset_transition(preset(), 100.0);
    for _ in 0..fade_frames / 2 {
        processor.mix_frame(Frame::default());
        assert!((gain_total(&processor) - 1.0).abs() < 1e-4);
    }
    processor.start_preset_transition(preset(), 100.0);
    assert_eq!(processor.outgoing.len(), 2);
    assert!((gain_total(&processor) - 1.0).abs() < 1e-4);

    for _ in 0..fade_frames - 1 {
        processor.mix_frame(Frame::default());
        assert!((gain_total(&processor) - 1.0).abs() < 1e-4);
    }
    assert!(processor.is_transitioning());
    processor.mix_frame(Frame::default());
    assert!(!processor.is_transitioning());
    assert_eq!(
        processor.live_ramp.value_at(processor.transition_frame),
        1.0
    );
}
