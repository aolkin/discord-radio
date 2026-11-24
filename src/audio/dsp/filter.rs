use crate::audio::SAMPLE_RATE;
use crate::audio::presets::lerp_struct;
use biquad::{Biquad, Coefficients, DirectForm1, ToHertz, Type};
use serde::{Deserialize, Serialize};

pub const FILTER_HZ: (f32, f32) = (20.0, 20000.0);

lerp_struct! {
    #[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, garde::Validate)]
    pub struct FilterParams {
        #[garde(range(min = FILTER_HZ.0, max = FILTER_HZ.1))]
        pub frequency: f32,
    }
}

#[derive(Clone)]
pub struct StereoFilter {
    response: Type<f32>,
    left: DirectForm1<f32>,
    right: DirectForm1<f32>,
}

impl StereoFilter {
    pub fn new(response: Type<f32>, frequency: f32) -> Self {
        let coefficients = coefficients(response, frequency);
        Self {
            response,
            left: DirectForm1::<f32>::new(coefficients),
            right: DirectForm1::<f32>::new(coefficients),
        }
    }

    pub fn set_frequency(&mut self, frequency: f32) {
        let coefficients = coefficients(self.response, frequency);
        self.left.update_coefficients(coefficients);
        self.right.update_coefficients(coefficients);
    }

    pub fn process_frame(&mut self, frame: [f32; 2]) -> [f32; 2] {
        [self.left.run(frame[0]), self.right.run(frame[1])]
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
