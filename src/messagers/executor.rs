use super::{Action, MessageContents, MessagerBinding, OutgoingMessage};
use crate::commands::message::build_message;
use crate::state::Data;
use anyhow::Context as _;
use poise::serenity_prelude as serenity;
use std::collections::VecDeque;

impl MessagerBinding {
    pub async fn execute(
        &mut self,
        data: Data,
        target: serenity::MessageId,
        action: Action,
    ) -> anyhow::Result<VecDeque<(serenity::MessageId, Action)>> {
        match action {
            Action::Message(message) => {
                let OutgoingMessage {
                    contents,
                    reply,
                    ephemeral,
                    chained,
                } = message;
                let reply = reply && self.ephemeral_message != Some(target);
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
                    crate::metrics::record_discord_api_error(
                        Some(self.guild_id.get()),
                        "delete_ephemeral_message",
                    );
                    tracing::error!("Failed to delete the previous ephemeral message: {e:#}");
                }
                return Ok(self.extract_ready(sent_id, chained));
            }
            Action::EditMessage(edit) => {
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
                self.channel_id
                    .create_reaction(crate::http(), target, emoji)
                    .await
                    .context("adding a reaction")?;
            }
            Action::RemoveReaction(emoji) => {
                self.channel_id
                    .delete_reaction(crate::http(), target, None, emoji)
                    .await
                    .context("removing a reaction")?;
            }
            Action::GiveRole { role, user } => {
                crate::http()
                    .add_member_role(self.guild_id, user, role, None)
                    .await
                    .context("giving a role")?;
            }
            Action::RemoveRole { role, user } => {
                crate::http()
                    .remove_member_role(self.guild_id, user, role, None)
                    .await
                    .context("removing a role")?;
            }
            Action::Command(command) => {
                command
                    .run(data, self.guild_id)
                    .await
                    .context("running a bot command")?;
            }
            Action::Activate(active) => return Ok(self.activate(active)),
            Action::StartTimer { timer, length } => self.start_timer(timer, length),
            Action::CancelTimer(timer) => self.cancel_timer(&timer),
            Action::TimerFinished(timer) => return Ok(self.finish_timer(target, &timer)),
        }
        Ok(VecDeque::new())
    }

    async fn send(
        &self,
        target: serenity::MessageId,
        reply: bool,
        contents: MessageContents,
    ) -> anyhow::Result<serenity::MessageId> {
        let mut builder = build_message(
            non_empty(contents.content),
            non_empty(contents.title),
            non_empty(contents.description),
        );
        if reply {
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
