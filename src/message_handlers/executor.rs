use super::{Action, HandlerBinding, OutgoingMessage, PendingAction, Response};
use crate::commands::message::build_message;
use anyhow::Context as _;
use poise::serenity_prelude as serenity;
use std::collections::VecDeque;
use std::time::SystemTime;

pub type Queue = VecDeque<(serenity::MessageId, Action)>;

pub struct Executor<'a> {
    pub http: &'a serenity::Http,
    pub channel_id: serenity::ChannelId,
    pub binding: &'a mut HandlerBinding,
}

impl Executor<'_> {
    pub fn split(&mut self, target: serenity::MessageId, responses: Vec<Response>) -> Queue {
        let mut ready = Queue::new();
        for response in responses {
            if response.delay.is_zero() {
                ready.push_back((target, response.action));
            } else {
                self.binding.pending.push(PendingAction {
                    deadline: SystemTime::now() + response.delay,
                    target,
                    action: response.action,
                });
            }
        }
        ready
    }

    pub async fn run(&mut self, mut queue: Queue) {
        while let Some((target, action)) = queue.pop_front() {
            if let Err(e) = self.execute(&mut queue, target, action).await {
                tracing::error!("Failed to run message handler action: {e:#}");
            }
        }
    }

    async fn execute(
        &mut self,
        queue: &mut Queue,
        target: serenity::MessageId,
        action: Action,
    ) -> anyhow::Result<()> {
        let http = self.http;
        let channel_id = self.channel_id;
        match action {
            Action::Message(message) => {
                let ephemeral = message.ephemeral;
                let reply = message.reply && self.binding.ephemeral_message != Some(target);
                let (sent_id, chained) = self
                    .send(target, reply, message)
                    .await
                    .context("sending a message")?;
                let ready = self.split(sent_id, chained);
                for item in ready.into_iter().rev() {
                    queue.push_front(item);
                }
                if ephemeral && let Some(previous) = self.binding.ephemeral_message.replace(sent_id)
                {
                    channel_id
                        .delete_message(http, previous)
                        .await
                        .context("deleting the previous ephemeral message")?;
                }
            }
            Action::EditMessage(edit) => {
                let mut builder = serenity::EditMessage::new().content(edit.content);
                builder = if edit.title.is_empty() && edit.description.is_empty() {
                    builder.embeds(Vec::new())
                } else {
                    builder.embed(
                        serenity::CreateEmbed::new()
                            .title(edit.title)
                            .description(edit.description),
                    )
                };
                channel_id
                    .edit_message(http, target, builder)
                    .await
                    .context("editing a message")?;
            }
            Action::AddReaction(emoji) => {
                channel_id
                    .create_reaction(http, target, emoji)
                    .await
                    .context("adding a reaction")?;
            }
            Action::RemoveReaction(emoji) => {
                channel_id
                    .delete_reaction(http, target, None, emoji)
                    .await
                    .context("removing a reaction")?;
            }
        }
        Ok(())
    }

    async fn send(
        &self,
        target: serenity::MessageId,
        reply: bool,
        message: OutgoingMessage,
    ) -> anyhow::Result<(serenity::MessageId, Vec<Response>)> {
        let mut builder = build_message(
            non_empty(message.contents.content),
            non_empty(message.contents.title),
            non_empty(message.contents.description),
        );
        if reply {
            builder = builder.reference_message((self.channel_id, target));
        }
        let sent = self.channel_id.send_message(self.http, builder).await?;
        Ok((sent.id, message.chained))
    }
}

fn non_empty(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}
