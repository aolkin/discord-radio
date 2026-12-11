macro_rules! kinds {
    (
        $params:ident,
        $any:ident,
        $input:ty,
        $($kind:ident($kind_params:ident)),* $(,)?
    ) => {
        #[derive(serde::Deserialize, serde::Serialize, Clone, Copy, Debug, PartialEq)]
        #[serde(tag = "kind", content = "params", rename_all = "snake_case")]
        #[allow(clippy::enum_variant_names)]
        pub enum $params {
            $($kind($kind_params),)*
        }

        impl garde::Validate for $params {
            type Context = ();

            fn validate_into(
                &self,
                context: &(),
                parent: &mut dyn FnMut() -> garde::Path,
                report: &mut garde::Report,
            ) {
                match self {
                    $(Self::$kind(params) => {
                        garde::Validate::validate_into(params, context, parent, report)
                    })*
                }
            }
        }

        #[derive(Clone)]
        #[allow(clippy::enum_variant_names)]
        pub enum $any {
            $($kind($kind),)*
        }

        impl $any {
            pub fn new(params: &$params, clock: &crate::audio::frame_counter::FrameCounter) -> Self {
                match params {
                    $($params::$kind(params) => Self::$kind($kind::new(params, clock)),)*
                }
            }

            #[allow(dead_code)]
            pub fn update(&mut self, params: &$params) {
                match (self, params) {
                    $((Self::$kind(inner), $params::$kind(params)) => {
                        inner.update(params);

                    })*
                    _ => unreachable!("params are for a different kind"),
                }
            }
        }

        impl FrameProcessor<$input> for $any {
            fn process_frame(&mut self, frame: $input) -> Frame {
                match self {
                    $(Self::$kind(inner) => inner.process_frame(frame),)*
                }
            }
        }
    };
}
