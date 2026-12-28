use super::buttons::button_rows;
use super::{Action, Destination, MessageContents, MessagerBinding, NO_MESSAGE, OutgoingMessage};
use crate::commands::message::build_message;
use crate::state::Data;
use anyhow::Context as _;
use poise::serenity_prelude::{self as serenity, Builder as _};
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
                    to,
                    buttons,
                    chained,
                    on_failure,
                } = message;
                let reply = reply && self.ephemeral_message != Some(target);
                let rows = button_rows(&buttons);
                let sent = match to {
                    Destination::Channel => {
                        self.send(target, reply, contents, rows).await.map(Some)
                    }
                    Destination::Private { interaction_token } => {
                        send_private(&interaction_token, contents, rows)
                            .await
                            .map(|()| None)
                    }
                    Destination::DirectMessages(user) => {
                        send_direct(user, contents, rows).await.map(|()| None)
                    }
                };
                let sent_id = match sent {
                    Ok(Some(sent_id)) => sent_id,
                    Ok(None) => return Ok(self.extract_ready(NO_MESSAGE, chained)),
                    Err(e) if !on_failure.is_empty() => {
                        tracing::warn!("Failed to send a message: {e:#}");
                        return Ok(self.extract_ready(target, on_failure));
                    }
                    Err(e) => return Err(e.context("sending a message")),
                };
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
                self.channel_id
                    .edit_message(
                        crate::http(),
                        target,
                        serenity::EditMessage::new()
                            .content(edit.content)
                            .embeds(embeds(edit.title, edit.description)),
                    )
                    .await
                    .context("editing a message")?;
            }
            Action::RemoveButtons { interaction_token } => {
                serenity::EditInteractionResponse::new()
                    .components(Vec::new())
                    .execute(crate::http(), &interaction_token)
                    .await
                    .context("removing the buttons of a message")?;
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
        rows: Vec<serenity::CreateActionRow>,
    ) -> anyhow::Result<serenity::MessageId> {
        let mut builder = create_message(contents, rows);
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

fn create_message(
    contents: MessageContents,
    rows: Vec<serenity::CreateActionRow>,
) -> serenity::CreateMessage {
    build_message(
        non_empty(contents.content),
        non_empty(contents.title),
        non_empty(contents.description),
    )
    .components(rows)
}

async fn send_direct(
    user: serenity::UserId,
    contents: MessageContents,
    rows: Vec<serenity::CreateActionRow>,
) -> anyhow::Result<()> {
    user.direct_message(crate::http(), create_message(contents, rows))
        .await?;
    Ok(())
}

async fn send_private(
    token: &str,
    contents: MessageContents,
    rows: Vec<serenity::CreateActionRow>,
) -> anyhow::Result<()> {
    serenity::CreateInteractionResponseFollowup::new()
        .content(contents.content)
        .embeds(embeds(contents.title, contents.description))
        .components(rows)
        .ephemeral(true)
        .execute(crate::http(), (None, token))
        .await?;
    Ok(())
}

fn embeds(title: String, description: String) -> Vec<serenity::CreateEmbed> {
    if title.is_empty() && description.is_empty() {
        return Vec::new();
    }
    vec![
        serenity::CreateEmbed::new()
            .title(title)
            .description(description),
    ]
}

fn non_empty(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}
