use super::{Action, HandlerBinding, IncomingMessage, OutgoingMessage, PendingAction, Response};
use crate::state::Data;
use poise::serenity_prelude as serenity;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::SystemTime;
use tokio::sync::Mutex;

type Http = Arc<serenity::Http>;
type Queue = VecDeque<(serenity::MessageId, Response)>;

fn channel_bindings(
    data: Data,
    channel_id: serenity::ChannelId,
) -> Option<Arc<Mutex<Vec<HandlerBinding>>>> {
    data.message_handlers
        .lock()
        .unwrap()
        .get(&channel_id)
        .cloned()
}

async fn save(data: Data, channel_id: serenity::ChannelId, bindings: &[HandlerBinding]) {
    if let Err(e) = data
        .state_store
        .save_message_handlers(channel_id, bindings)
        .await
    {
        tracing::error!("Failed to save message handlers: {e:#}");
    }
}

pub async fn dispatch(
    data: Data,
    http: Http,
    channel_id: serenity::ChannelId,
    message_id: serenity::MessageId,
    incoming: IncomingMessage,
) {
    let Some(bindings) = channel_bindings(data, channel_id) else {
        return;
    };
    let mut bindings = bindings.lock().await;

    for binding in bindings.iter_mut() {
        let queue = binding
            .handler
            .handle(&incoming)
            .into_iter()
            .map(|response| (message_id, response))
            .collect();
        run(data, &http, channel_id, binding, queue).await;
    }

    save(data, channel_id, &bindings).await;
}

pub fn schedule(data: Data, http: Http, pending: &PendingAction) {
    let wait = pending
        .deadline
        .duration_since(SystemTime::now())
        .unwrap_or_default();
    let channel_id = pending.channel_id;
    let id = pending.id;
    tokio::spawn(async move {
        tokio::time::sleep(wait).await;
        run_pending(data, http, channel_id, id).await;
    });
}

async fn run_pending(data: Data, http: Http, channel_id: serenity::ChannelId, id: u64) {
    let Some(bindings) = channel_bindings(data, channel_id) else {
        return;
    };
    let mut bindings = bindings.lock().await;
    let Some((binding, pending)) = bindings.iter_mut().find_map(|binding| {
        let index = binding
            .pending
            .iter()
            .position(|pending| pending.id == id)?;
        let pending = binding.pending.remove(index);
        Some((binding, pending))
    }) else {
        return;
    };

    let response = Response {
        delay: None,
        ..pending.response
    };
    run(
        data,
        &http,
        channel_id,
        binding,
        VecDeque::from([(pending.target, response)]),
    )
    .await;

    save(data, channel_id, &bindings).await;
}

async fn run(
    data: Data,
    http: &Http,
    channel_id: serenity::ChannelId,
    binding: &mut HandlerBinding,
    mut queue: Queue,
) {
    while let Some((target, response)) = queue.pop_front() {
        if let Some(delay) = response.delay.filter(|delay| !delay.is_zero()) {
            let pending = PendingAction {
                id: rand::random(),
                deadline: SystemTime::now() + delay,
                channel_id,
                target,
                response,
            };
            schedule(data, http.clone(), &pending);
            binding.pending.push(pending);
            continue;
        }

        match response.action {
            Action::Message(message) => {
                let ephemeral = message.ephemeral;
                let (sent_id, chained) = match send(http, channel_id, target, message).await {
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

async fn send(
    http: &Http,
    channel_id: serenity::ChannelId,
    target: serenity::MessageId,
    message: OutgoingMessage,
) -> anyhow::Result<(serenity::MessageId, Vec<Response>)> {
    let mut builder = serenity::CreateMessage::new();
    if let Some(content) = message.content {
        builder = builder.content(content);
    }
    if message.title.is_some() || message.description.is_some() {
        let mut embed = serenity::CreateEmbed::new();
        if let Some(title) = message.title {
            embed = embed.title(title);
        }
        if let Some(description) = message.description {
            embed = embed.description(description);
        }
        builder = builder.embed(embed);
    }
    if message.reply {
        builder = builder.reference_message((channel_id, target));
    }
    let sent = channel_id.send_message(http, builder).await?;
    Ok((sent.id, message.chained))
}
