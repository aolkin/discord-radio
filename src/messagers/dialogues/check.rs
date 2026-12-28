use super::definition::{Answer, DialogueDefinition, Step};
use crate::messagers::games::{Place, RuleCheck, check_unique_name};
use anyhow::{Context as _, ensure};
use std::collections::HashSet;

/// Discord's limit for one message.
const MAX_BUTTONS: usize = 25;

impl DialogueDefinition {
    pub fn check(&self) -> anyhow::Result<()> {
        let named_reaches = &self.declarations.check()?;
        let check = RuleCheck {
            declarations: &self.declarations,
            named_reaches,
            place: Place::Dialogue,
        };
        check.message(&self.intro).context("intro")?;
        ensure!(!self.steps.is_empty(), "a dialogue needs at least one step");
        let mut names = HashSet::new();
        for step in &self.steps {
            check_unique_name(&step.name, &mut names)
                .with_context(|| format!("step '{}'", step.name))?;
        }
        for step in &self.steps {
            self.check_step(step, &check)
                .with_context(|| format!("step '{}'", step.name))?;
        }
        Ok(())
    }

    fn check_step(&self, step: &Step, check: &RuleCheck) -> anyhow::Result<()> {
        check.message(&step.text)?;
        check.rule(&[], &step.actions)?;
        ensure!(
            step.choices.len() + usize::from(step.typed.is_some()) <= MAX_BUTTONS,
            "a step can have at most {MAX_BUTTONS} buttons"
        );
        for (index, choice) in step.choices.iter().enumerate() {
            check
                .message(&choice.label)
                .context("label")
                .and_then(|()| self.check_answer(&choice.answer, check))
                .with_context(|| format!("choice {}", index + 1))?;
        }
        if let Some(typed) = &step.typed {
            check
                .message(&typed.label)
                .context("label of the typed answer")?;
            check
                .message(&typed.no_match)
                .context("reply when no answer matches")?;
            for (index, answer) in typed.answers.iter().enumerate() {
                self.check_answer(answer, check)
                    .with_context(|| format!("typed answer {}", index + 1))?;
            }
        }
        if let Some(timeout) = &step.timeout {
            check
                .delay(Some(&timeout.seconds))
                .and_then(|()| self.step(&timeout.goto).map(drop))
                .context("timeout")?;
        }
        Ok(())
    }

    fn check_answer(&self, answer: &Answer, check: &RuleCheck) -> anyhow::Result<()> {
        check.rule(&answer.conditions, &answer.actions)?;
        self.step(&answer.goto).map(drop)
    }
}
