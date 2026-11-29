use super::digits::{byte_digits, file_name, required_files};
use super::{EncodedMessage, EncodedStep, Encoder};
use rand::seq::IndexedRandom;
use std::time::Duration;

const NAME: &str = "base36";
const DIGITS: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGIT_PAUSE: Duration = Duration::from_millis(50);
const BYTE_PAUSE: Duration = Duration::from_millis(800);
const MASK: [char; 3] = ['#', '$', '%'];

pub struct Base36;

impl Encoder for Base36 {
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
                *MASK.choose(&mut rng).expect("mask is not empty")
            } else {
                c
            }
        })
        .collect()
}
