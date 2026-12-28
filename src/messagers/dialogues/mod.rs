mod check;
mod definition;
mod running_dialogue;
#[cfg(test)]
mod tests;

pub use definition::DialogueDefinition;
pub use running_dialogue::{DialogueConfig, RunningDialogue};
