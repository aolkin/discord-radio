use std::ops::{Add, AddAssign, Index, Mul};

#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Frame([f32; 2]);

impl Frame {
    pub fn mono(sample: f32) -> Self {
        Self([sample; 2])
    }

    pub fn to_mono(self) -> f32 {
        (self[0] + self[1]) * 0.5
    }

    pub fn map_samples(self, f: impl FnMut(f32) -> f32) -> Self {
        Self(self.0.map(f))
    }
}

impl Add for Frame {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        Self([self[0] + rhs[0], self[1] + rhs[1]])
    }
}

impl AddAssign for Frame {
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}

impl Mul<f32> for Frame {
    type Output = Self;

    fn mul(self, rhs: f32) -> Self::Output {
        Self([self[0] * rhs, self[1] * rhs])
    }
}

impl Index<usize> for Frame {
    type Output = f32;

    fn index(&self, index: usize) -> &f32 {
        &self.0[index]
    }
}

impl From<[f32; 2]> for Frame {
    fn from(value: [f32; 2]) -> Self {
        Self(value)
    }
}
