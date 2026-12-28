use crate::messagers::{Action, Response};
use serenity::model::channel::ReactionType;
use std::time::Duration;

const CLOCKS: [&str; 12] = [
    "🕛", "🕐", "🕑", "🕒", "🕓", "🕔", "🕕", "🕖", "🕗", "🕘", "🕙", "🕚",
];

pub fn countdown(remaining: f64, total: f64) -> Vec<Response> {
    let remaining = remaining.max(0.0);
    let step = total.max(remaining) / 12.0;
    let parts = ((remaining / step).ceil() as usize).clamp(1, 12);
    let changes = (1..parts).rev().filter_map(|part| {
        let seconds = remaining - part as f64 * step;
        let delay = Duration::try_from_secs_f64(seconds.max(0.0)).ok()?;
        let actions = [
            Action::AddReaction(clock(part)),
            Action::RemoveReaction(clock(part + 1)),
        ];
        Some(actions.map(|action| Response { action, delay }))
    });
    std::iter::once(Response::immediate(Action::AddReaction(clock(parts))))
        .chain(changes.flatten())
        .collect()
}

fn clock(part: usize) -> ReactionType {
    ReactionType::Unicode(CLOCKS[part - 1].to_string())
}
