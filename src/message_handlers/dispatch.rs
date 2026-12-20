use super::{Action, HandlerBinding, IncomingMessage, OutgoingMessage, PendingAction, Response};
use crate::audio::dj::segments::Completed;
use crate::state::Data;
use anyhow::Context as _;
use poise::serenity_prelude as serenity;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Instant, SystemTime};
use tokio::sync::mpsc;

type Queue = VecDeque<(serenity::MessageId, Action)>;

pub enum MessageHandlerCommand {
    Message(IncomingMessage),
}

pub struct MessageHandlerRunner {
    data: Data,
    http: Arc<serenity::Http>,
    channel_id: serenity::ChannelId,
    bindings: Vec<HandlerBinding>,
    commands: mpsc::UnboundedReceiver<MessageHandlerCommand>,
}

impl MessageHandlerRunner {
    pub fn spawn(
        data: Data,
        http: Arc<serenity::Http>,
        channel_id: serenity::ChannelId,
        bindings: Vec<HandlerBinding>,
    ) -> mpsc::UnboundedSender<MessageHandlerCommand> {
        let (sender, commands) = mpsc::unbounded_channel();
        tokio::spawn(
            Self {
                data,
                http,
                channel_id,
                bindings,
                commands,
            }
            .run(),
        );
        sender
    }

    fn next_deadline(&self) -> Completed {
        self.bindings
            .iter()
            .flat_map(|binding| &binding.pending)
            .map(|pending| pending.deadline)
            .min()
            .map_or_else(Completed::never, |deadline| {
                Completed::at(
                    Instant::now()
                        + deadline
                            .duration_since(SystemTime::now())
                            .unwrap_or_default(),
                )
            })
    }

    async fn run(mut self) {
        loop {
            let deadline = self.next_deadline();
            tokio::select! {
                command = self.commands.recv() => match command {
                    Some(command) => self.command(command).await,
                    None => return,
                },
                () = deadline => self.run_due().await,
            }

            if let Err(e) = self
                .data
                .state_store
                .save_message_handlers(self.channel_id, &self.bindings)
                .await
            {
                tracing::error!("Failed to save message handlers: {e:#}");
            }
        }
    }

    async fn command(&mut self, command: MessageHandlerCommand) {
        match command {
            MessageHandlerCommand::Message(incoming) => {
                for binding in &mut self.bindings {
                    let responses = binding.handler.handle(&incoming);
                    let mut executor = Executor {
                        http: &self.http,
                        channel_id: self.channel_id,
                        binding,
                    };
                    let queue = executor.split(incoming.message_id, responses);
                    executor.run(queue).await;
                }
            }
        }
    }

    async fn run_due(&mut self) {
        let now = SystemTime::now();
        for binding in &mut self.bindings {
            let due: Queue = binding
                .pending
                .extract_if(.., |pending| pending.deadline <= now)
                .map(|pending| (pending.target, pending.action))
                .collect();
            Executor {
                http: &self.http,
                channel_id: self.channel_id,
                binding,
            }
            .run(due)
            .await;
        }
    }
}

struct Executor<'a> {
    http: &'a serenity::Http,
    channel_id: serenity::ChannelId,
    binding: &'a mut HandlerBinding,
}

impl Executor<'_> {
    fn split(&mut self, target: serenity::MessageId, responses: Vec<Response>) -> Queue {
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

    async fn run(&mut self, mut queue: Queue) {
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
        let mut builder = crate::commands::message::build_message(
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
