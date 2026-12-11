use crate::audio::SAMPLE_RATE;
use crate::audio::frame::Frame;
use crate::audio::frame_counter::FrameCounter;
use crate::audio::ramp::{EDIT_RAMP_FRAMES, Ramp};
use biquad::{Biquad, Coefficients, DirectForm1, ToHertz, Type};

pub const FILTER_HZ: (f32, f32) = (20.0, 20000.0);

#[derive(Clone)]
pub struct StereoFilter {
    response: Type<f32>,
    frequency: Ramp,
    applied: f32,
    left: DirectForm1<f32>,
    right: DirectForm1<f32>,
}

impl StereoFilter {
    pub fn new(response: Type<f32>, frequency: f32, clock: &FrameCounter) -> Self {
        let coefficients = coefficients(response, frequency);
        Self {
            response,
            frequency: Ramp::steady(frequency, clock),
            applied: frequency,
            left: DirectForm1::<f32>::new(coefficients),
            right: DirectForm1::<f32>::new(coefficients),
        }
    }

    pub fn set_frequency(&mut self, frequency: f32) {
        self.frequency.retarget(frequency, EDIT_RAMP_FRAMES);
    }

    pub fn process_frame(&mut self, frame: Frame) -> Frame {
        let frequency = self.frequency.current_value();
        if frequency != self.applied {
            self.applied = frequency;
            let coefficients = coefficients(self.response, frequency);
            self.left.update_coefficients(coefficients);
            self.right.update_coefficients(coefficients);
        }
        [self.left.run(frame[0]), self.right.run(frame[1])].into()
    }
}

fn coefficients(response: Type<f32>, frequency: f32) -> Coefficients<f32> {
    Coefficients::<f32>::from_params(
        response,
        SAMPLE_RATE.hz(),
        frequency.hz(),
        biquad::Q_BUTTERWORTH_F32,
    )
    .unwrap()
}
