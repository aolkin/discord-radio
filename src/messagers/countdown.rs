use super::{Action, Response, delay_from_secs};
use serde::{Deserialize, Serialize};
use serenity::model::channel::ReactionType;
use std::collections::VecDeque;

const CLOCKS: [&str; 12] = [
    "🕛", "🕐", "🕑", "🕒", "🕓", "🕔", "🕕", "🕖", "🕗", "🕘", "🕙", "🕚",
];

/// A clock reaction that shows how many twelfths of `total` seconds are left.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Countdown {
    pub remaining: f64,
    pub total: f64,
}

impl Countdown {
    /// Adds the first clock, then ticks down to the last twelfth.
    pub fn responses(self) -> Vec<Response> {
        let remaining = self.remaining.max(0.0);
        let step = self.total.max(remaining) / 12.0;
        let parts = ((remaining / step).ceil() as usize).clamp(1, 12);
        let ticks = (1..parts).rev().filter_map(|part| {
            let delay = delay_from_secs(remaining - part as f64 * step).ok()?;
            Some(Response {
                action: Action::ClockTick(part),
                delay,
            })
        });
        std::iter::once(Response::immediate(Action::AddReaction(clock(parts))))
            .chain(ticks)
            .collect()
    }
}

/// Replaces the clock of the twelfth before with the one for `part` twelfths.
pub fn tick(part: usize) -> VecDeque<Action> {
    VecDeque::from([
        Action::AddReaction(clock(part)),
        Action::RemoveReaction(clock(part + 1)),
    ])
}

fn clock(part: usize) -> ReactionType {
    ReactionType::Unicode(CLOCKS[part - 1].to_string())
}
