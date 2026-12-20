use super::{Action, HandlerBinding, IncomingMessage, OutgoingMessage, PendingAction, Response};
use crate::audio::dj::segments::Completed;
use crate::state::Data;
use anyhow::Context as _;
use poise::serenity_prelude as serenity;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use tokio::sync::mpsc;

type Queue = VecDeque<(serenity::MessageId, Response)>;

pub enum Command {
    Message(IncomingMessage),
}

pub type Runner = mpsc::UnboundedSender<Command>;

struct ChannelRunner {
    data: Data,
    http: Arc<serenity::Http>,
    channel_id: serenity::ChannelId,
    bindings: Vec<HandlerBinding>,
    commands: mpsc::UnboundedReceiver<Command>,
}

pub fn spawn(
    data: Data,
    http: Arc<serenity::Http>,
    channel_id: serenity::ChannelId,
    bindings: Vec<HandlerBinding>,
) -> Runner {
    let (runner, commands) = mpsc::unbounded_channel();
    tokio::spawn(
        ChannelRunner {
            data,
            http,
            channel_id,
            bindings,
            commands,
        }
        .run(),
    );
    runner
}

pub fn dispatch(data: Data, channel_id: serenity::ChannelId, incoming: IncomingMessage) {
    if let Some(runner) = data.message_handlers.lock().unwrap().get(&channel_id)
        && runner.send(Command::Message(incoming)).is_err()
    {
        tracing::error!("The message handler runner for channel {channel_id} has stopped");
    }
}

impl ChannelRunner {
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

    async fn command(&mut self, command: Command) {
        match command {
            Command::Message(incoming) => {
                for binding in &mut self.bindings {
                    let queue = binding
                        .handler
                        .handle(&incoming)
                        .into_iter()
                        .map(|response| (incoming.message_id, response))
                        .collect();
                    run(&self.http, self.channel_id, binding, queue).await;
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
                .map(|pending| {
                    (
                        pending.target,
                        Response {
                            delay: Duration::ZERO,
                            ..pending.response
                        },
                    )
                })
                .collect();
            run(&self.http, self.channel_id, binding, due).await;
        }
    }
}

async fn run(
    http: &serenity::Http,
    channel_id: serenity::ChannelId,
    binding: &mut HandlerBinding,
    mut queue: Queue,
) {
    while let Some((target, response)) = queue.pop_front() {
        if !response.delay.is_zero() {
            binding.pending.push(PendingAction {
                deadline: SystemTime::now() + response.delay,
                target,
                response,
            });
            continue;
        }

        if let Err(e) = execute(
            http,
            channel_id,
            binding,
            &mut queue,
            target,
            response.action,
        )
        .await
        {
            tracing::error!("Failed to run message handler response: {e:#}");
        }
    }
}

async fn execute(
    http: &serenity::Http,
    channel_id: serenity::ChannelId,
    binding: &mut HandlerBinding,
    queue: &mut Queue,
    target: serenity::MessageId,
    action: Action,
) -> anyhow::Result<()> {
    match action {
        Action::Message(message) => {
            let ephemeral = message.ephemeral;
            let reply = message.reply && binding.ephemeral_message != Some(target);
            let (sent_id, chained) = send(http, channel_id, target, reply, message)
                .await
                .context("sending a message")?;
            for response in chained.into_iter().rev() {
                queue.push_front((sent_id, response));
            }
            if ephemeral && let Some(previous) = binding.ephemeral_message.replace(sent_id) {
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

fn non_empty(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

async fn send(
    http: &serenity::Http,
    channel_id: serenity::ChannelId,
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
        builder = builder.reference_message((channel_id, target));
    }
    let sent = channel_id.send_message(http, builder).await?;
    Ok((sent.id, message.chained))
}
