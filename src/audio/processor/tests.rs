use super::*;

fn gain_total(processor: &AudioProcessor) -> f32 {
    processor.live_ramp.current_value()
        + processor
            .outgoing
            .iter()
            .map(|o| o.ramp.current_value())
            .sum::<f32>()
}

#[test]
fn overlapping_fades_keep_gains_summing_to_one_and_drop_finished_chains() {
    let mut processor = AudioProcessor::new(SignalParameters::default());
    let fade_frames = (SAMPLE_RATE / 10) as usize;

    processor.start_preset_transition(SignalParameters::default(), 100.0);
    for _ in 0..fade_frames / 2 {
        processor.mix_frame(Frame::default());
        assert!((gain_total(&processor) - 1.0).abs() < 1e-4);
    }
    processor.start_preset_transition(SignalParameters::default(), 100.0);
    assert_eq!(processor.outgoing.len(), 2);
    assert!((gain_total(&processor) - 1.0).abs() < 1e-4);

    for _ in 0..fade_frames - 1 {
        processor.mix_frame(Frame::default());
        assert!((gain_total(&processor) - 1.0).abs() < 1e-4);
    }
    assert!(processor.is_transitioning());
    processor.mix_frame(Frame::default());
    assert!(!processor.is_transitioning());
    assert_eq!(processor.live_ramp.current_value(), 1.0);
}
