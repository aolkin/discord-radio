use super::{Action, HandlerBinding, IncomingMessage, OutgoingMessage, PendingAction, Response};
use crate::state::Data;
use poise::serenity_prelude as serenity;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use tokio::sync::mpsc;

type Queue = VecDeque<(serenity::MessageId, Response)>;

pub enum Command {
    Message {
        message_id: serenity::MessageId,
        incoming: IncomingMessage,
    },
}

pub type Runner = mpsc::UnboundedSender<Command>;

pub fn spawn(
    data: Data,
    http: Arc<serenity::Http>,
    channel_id: serenity::ChannelId,
    bindings: Vec<HandlerBinding>,
) -> Runner {
    let (runner, commands) = mpsc::unbounded_channel();
    tokio::spawn(run_channel(data, http, channel_id, bindings, commands));
    runner
}

pub fn dispatch(
    data: Data,
    channel_id: serenity::ChannelId,
    message_id: serenity::MessageId,
    incoming: IncomingMessage,
) {
    if let Some(runner) = data.message_handlers.lock().unwrap().get(&channel_id)
        && runner
            .send(Command::Message {
                message_id,
                incoming,
            })
            .is_err()
    {
        tracing::error!("The message handler runner for channel {channel_id} has stopped");
    }
}

async fn run_channel(
    data: Data,
    http: Arc<serenity::Http>,
    channel_id: serenity::ChannelId,
    mut bindings: Vec<HandlerBinding>,
    mut commands: mpsc::UnboundedReceiver<Command>,
) {
    loop {
        let next = bindings
            .iter()
            .flat_map(|binding| &binding.pending)
            .map(|pending| pending.deadline)
            .min();
        let wait = async {
            match next {
                Some(deadline) => {
                    let wait = deadline
                        .duration_since(SystemTime::now())
                        .unwrap_or_default();
                    tokio::time::sleep(wait).await;
                }
                None => std::future::pending().await,
            }
        };

        tokio::select! {
            command = commands.recv() => match command {
                Some(Command::Message { message_id, incoming }) => {
                    for binding in &mut bindings {
                        let queue = binding
                            .handler
                            .handle(&incoming)
                            .into_iter()
                            .map(|response| (message_id, response))
                            .collect();
                        run(&http, channel_id, binding, queue).await;
                    }
                }
                None => return,
            },
            () = wait => {
                let now = SystemTime::now();
                for binding in &mut bindings {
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
                    run(&http, channel_id, binding, due).await;
                }
            }
        }

        if let Err(e) = data
            .state_store
            .save_message_handlers(channel_id, &bindings)
            .await
        {
            tracing::error!("Failed to save message handlers: {e:#}");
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
            let pending = PendingAction {
                id: rand::random(),
                deadline: SystemTime::now() + response.delay,
                channel_id,
                target,
                response,
            };
            binding.pending.push(pending);
            continue;
        }

        match response.action {
            Action::Message(message) => {
                let ephemeral = message.ephemeral;
                let reply = message.reply && binding.ephemeral_message != Some(target);
                let (sent_id, chained) = match send(http, channel_id, target, reply, message).await
                {
                    Ok(sent) => sent,
                    Err(e) => {
                        tracing::error!("Failed to send message handler message: {e:#}");
                        continue;
                    }
                };
                if ephemeral
                    && let Some(previous) = binding.ephemeral_message.replace(sent_id)
                    && let Err(e) = channel_id.delete_message(http, previous).await
                {
                    tracing::error!("Failed to delete previous ephemeral message: {e:#}");
                }
                for response in chained.into_iter().rev() {
                    queue.push_front((sent_id, response));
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
                if let Err(e) = channel_id.edit_message(http, target, builder).await {
                    tracing::error!("Failed to edit message handler message: {e:#}");
                }
            }
            Action::AddReaction(emoji) => {
                if let Err(e) = channel_id.create_reaction(http, target, emoji).await {
                    tracing::error!("Failed to add message handler reaction: {e:#}");
                }
            }
            Action::RemoveReaction(emoji) => {
                if let Err(e) = channel_id.delete_reaction(http, target, None, emoji).await {
                    tracing::error!("Failed to remove message handler reaction: {e:#}");
                }
            }
        }
    }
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
