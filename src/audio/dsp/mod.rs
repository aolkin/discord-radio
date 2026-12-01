pub mod chain;
pub mod effects;
pub mod filter;
pub mod lfo;

pub trait FrameProcessor {
    fn process_frame(&mut self, frame: [f32; 2]) -> [f32; 2];
}

pub trait Effect: FrameProcessor + Clone {
    type Params;

    fn new(params: &Self::Params) -> Self;
    #[allow(dead_code)]
    fn update(&mut self, params: &Self::Params);
}
