pub trait Lerp {
    fn lerp(&self, other: &Self, t: f32) -> Self;
}

impl Lerp for f32 {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        self * (1.0 - t) + other * t
    }
}

macro_rules! lerp_struct {
    (
        $(#[$meta:meta])*
        pub struct $name:ident { $($(#[$field_meta:meta])* pub $field:ident: $type:ty,)* }
    ) => {
        $(#[$meta])*
        pub struct $name { $($(#[$field_meta])* pub $field: $type,)* }

        impl $crate::audio::lerp::Lerp for $name {
            fn lerp(&self, other: &Self, t: f32) -> Self {
                Self { $($field: self.$field.lerp(&other.$field, t),)* }
            }
        }
    };
}

pub(crate) use lerp_struct;
