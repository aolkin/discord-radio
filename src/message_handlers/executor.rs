use super::{Action, HandlerBinding, MessageContents, OutgoingMessage};
use crate::commands::message::build_message;
use anyhow::Context as _;
use poise::serenity_prelude as serenity;
use std::collections::VecDeque;

struct Executor<'a> {
    http: &'a serenity::Http,
    channel_id: serenity::ChannelId,
    binding: &'a mut HandlerBinding,
    ended: bool,
}

pub async fn run(
    http: &serenity::Http,
    channel_id: serenity::ChannelId,
    binding: &mut HandlerBinding,
    mut queue: VecDeque<(serenity::MessageId, Action)>,
) -> bool {
    let mut executor = Executor {
        http,
        channel_id,
        binding,
        ended: false,
    };
    while let Some((target, action)) = queue.pop_front() {
        if let Err(e) = executor.execute(&mut queue, target, action).await {
            tracing::error!("Failed to run message handler action: {e:#}");
        }
    }
    executor.ended
}

impl Executor<'_> {
    async fn execute(
        &mut self,
        queue: &mut VecDeque<(serenity::MessageId, Action)>,
        target: serenity::MessageId,
        action: Action,
    ) -> anyhow::Result<()> {
        match action {
            Action::Message(message) => {
                let OutgoingMessage {
                    contents,
                    reply,
                    ephemeral,
                    chained,
                } = message;
                let reply = reply && self.binding.ephemeral_message != Some(target);
                let sent_id = self
                    .send(target, reply, contents)
                    .await
                    .context("sending a message")?;
                let mut ready = self.binding.extract_ready(sent_id, chained);
                ready.append(queue);
                *queue = ready;
                if ephemeral && let Some(previous) = self.binding.ephemeral_message.replace(sent_id)
                {
                    self.channel_id
                        .delete_message(self.http, previous)
                        .await
                        .context("deleting the previous ephemeral message")?;
                }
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
                        self.http,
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
                    .create_reaction(self.http, target, emoji)
                    .await
                    .context("adding a reaction")?;
            }
            Action::RemoveReaction(emoji) => {
                self.channel_id
                    .delete_reaction(self.http, target, None, emoji)
                    .await
                    .context("removing a reaction")?;
            }
            Action::End => self.ended = true,
        }
        Ok(())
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
        Ok(self.channel_id.send_message(self.http, builder).await?.id)
    }
}

fn non_empty(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}
