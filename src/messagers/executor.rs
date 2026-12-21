use super::{Action, MessageContents, MessagerBinding, OutgoingMessage};
use crate::commands::message::build_message;
use anyhow::Context as _;
use poise::serenity_prelude as serenity;
use std::collections::VecDeque;

impl MessagerBinding {
    pub async fn execute(
        &mut self,
        target: Option<serenity::MessageId>,
        action: Action,
    ) -> anyhow::Result<VecDeque<(Option<serenity::MessageId>, Action)>> {
        match action {
            Action::Message(message) => {
                let OutgoingMessage {
                    contents,
                    reply,
                    ephemeral,
                    chained,
                } = message;
                let reply =
                    reply && target.is_none_or(|target| self.ephemeral_message != Some(target));
                let sent_id = self
                    .send(target, reply, contents)
                    .await
                    .context("sending a message")?;
                if ephemeral
                    && let Some(previous) = self.ephemeral_message.replace(sent_id)
                    && let Err(e) = self
                        .channel_id
                        .delete_message(crate::http(), previous)
                        .await
                {
                    tracing::error!("Failed to delete the previous ephemeral message: {e:#}");
                }
                return Ok(self.extract_ready(Some(sent_id), chained));
            }
            Action::EditMessage(edit) => {
                let target = target.context("no message to edit")?;
                let embeds = if edit.title.is_empty() && edit.description.is_empty() {
                    Vec::new()
                } else {
                    vec![
                        serenity::CreateEmbed::new()
                            .title(edit.title)
                            .description(edit.description),
                    ]
                };
                self.channel_id
                    .edit_message(
                        crate::http(),
                        target,
                        serenity::EditMessage::new()
                            .content(edit.content)
                            .embeds(embeds),
                    )
                    .await
                    .context("editing a message")?;
            }
            Action::AddReaction(emoji) => {
                let target = target.context("no message to react to")?;
                self.channel_id
                    .create_reaction(crate::http(), target, emoji)
                    .await
                    .context("adding a reaction")?;
            }
            Action::RemoveReaction(emoji) => {
                let target = target.context("no message to react to")?;
                self.channel_id
                    .delete_reaction(crate::http(), target, None, emoji)
                    .await
                    .context("removing a reaction")?;
            }
        }
        Ok(VecDeque::new())
    }

    async fn send(
        &self,
        target: Option<serenity::MessageId>,
        reply: bool,
        contents: MessageContents,
    ) -> anyhow::Result<serenity::MessageId> {
        let mut builder = build_message(
            non_empty(contents.content),
            non_empty(contents.title),
            non_empty(contents.description),
        );
        if reply && let Some(target) = target {
            builder = builder.reference_message((self.channel_id, target));
        }
        Ok(self
            .channel_id
            .send_message(crate::http(), builder)
            .await?
            .id)
    }
}

fn non_empty(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}
