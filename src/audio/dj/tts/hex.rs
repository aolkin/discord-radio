use super::digits::{byte_digits, file_name, required_files};
use super::{EncodedMessage, EncodedStep, Encoder};
use rand::RngExt;
use std::time::Duration;

const NAME: &str = "hex";
const DIGITS: &str = "0123456789ABCDEF";
const DIGIT_PAUSE: Duration = Duration::from_millis(50);
const BYTE_PAUSE: Duration = Duration::from_millis(800);

pub struct Hex;

impl Encoder for Hex {
    fn required_files(&self, prefix: &str) -> Vec<String> {
        required_files(prefix, NAME, DIGITS)
    }

    fn encode(&self, prefix: &str, text: &str) -> anyhow::Result<EncodedMessage> {
        Ok(EncodedMessage {
            hint: mask_text(text),
            steps: steps(prefix, text),
        })
    }
}

fn steps(prefix: &str, text: &str) -> Vec<EncodedStep> {
    let sound = |digit: char| EncodedStep::Sound(file_name(prefix, NAME, digit));
    text.bytes()
        .flat_map(|byte| {
            let [high, low] = byte_digits(byte, DIGITS);
            [
                sound(high),
                EncodedStep::Pause(DIGIT_PAUSE),
                sound(low),
                EncodedStep::Pause(BYTE_PAUSE),
            ]
        })
        .collect()
}

fn mask_text(text: &str) -> String {
    let mut rng = rand::rng();
    text.chars()
        .map(|c| {
            if c.is_alphanumeric() {
                if rng.random_bool(0.5) { '?' } else { '¿' }
            } else {
                c
            }
        })
        .collect()
}
