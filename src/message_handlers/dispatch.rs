use super::{Action, IncomingMessage, OutgoingMessage, Response};
use crate::state::Data;
use poise::serenity_prelude as serenity;
use std::collections::{HashMap, VecDeque};

pub async fn dispatch(
    data: Data,
    http: &serenity::Http,
    channel_id: serenity::ChannelId,
    message_id: serenity::MessageId,
    incoming: IncomingMessage,
) {
    let Some(bindings) = data
        .message_handlers
        .lock()
        .unwrap()
        .get(&channel_id)
        .cloned()
    else {
        return;
    };
    let mut bindings = bindings.lock().await;

    for binding in bindings.iter_mut() {
        let mut queue: VecDeque<(serenity::MessageId, Response)> = binding
            .handler
            .handle(&incoming)
            .into_iter()
            .map(|response| (message_id, response))
            .collect();

        let mut ephemeral_reactions = HashMap::new();
        while let Some((target, response)) = queue.pop_front() {
            match response.action {
                Action::Message(message) => {
                    let (sent_id, chained) = match send(http, channel_id, target, message).await {
                        Ok(sent) => sent,
                        Err(e) => {
                            tracing::error!("Failed to send message handler message: {e:#}");
                            continue;
                        }
                    };
                    if response.ephemeral {
                        replace_message(http, channel_id, &mut binding.ephemeral_message, sent_id)
                            .await;
                    }
                    for response in chained.into_iter().rev() {
                        queue.push_front((sent_id, response));
                    }
                }
                Action::Reaction(emoji) => {
                    if let Err(e) = channel_id
                        .create_reaction(http, target, emoji.clone())
                        .await
                    {
                        tracing::error!("Failed to add message handler reaction: {e:#}");
                        continue;
                    }
                    if response.ephemeral {
                        replace_reaction(http, channel_id, &mut ephemeral_reactions, target, emoji)
                            .await;
                    }
                }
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

async fn send(
    http: &serenity::Http,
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

async fn replace_message(
    http: &serenity::Http,
    channel_id: serenity::ChannelId,
    ephemeral_message: &mut Option<serenity::MessageId>,
    sent_id: serenity::MessageId,
) {
    let Some(previous) = ephemeral_message.replace(sent_id) else {
        return;
    };
    if let Err(e) = channel_id.delete_message(http, previous).await {
        tracing::error!("Failed to delete previous ephemeral message: {e:#}");
    }
}

async fn replace_reaction(
    http: &serenity::Http,
    channel_id: serenity::ChannelId,
    ephemeral_reactions: &mut HashMap<serenity::MessageId, serenity::ReactionType>,
    target: serenity::MessageId,
    emoji: serenity::ReactionType,
) {
    let Some(previous) = ephemeral_reactions.insert(target, emoji.clone()) else {
        return;
    };
    if previous == emoji {
        return;
    }
    if let Err(e) = channel_id
        .delete_reaction(http, target, None, previous)
        .await
    {
        tracing::error!("Failed to delete previous ephemeral reaction: {e:#}");
    }
}
