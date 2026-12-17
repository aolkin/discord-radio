use super::{Action, EphemeralRef, IncomingMessage, Response};
use crate::state::Data;
use poise::serenity_prelude as serenity;
use std::collections::VecDeque;

pub async fn dispatch(data: Data, http: &serenity::Http, incoming: IncomingMessage) {
    let channel_id = incoming.channel_id;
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
            .map(|response| (incoming.message_id, response))
            .collect();

        while let Some((target, response)) = queue.pop_front() {
            let (sent, attached) = match execute(http, channel_id, target, response.action).await {
                Ok(result) => result,
                Err(e) => {
                    tracing::error!("Failed to execute message handler response: {e:#}");
                    continue;
                }
            };

            if response.ephemeral
                && let Some(previous) = binding.last_ephemeral.replace(sent.clone())
                && let Err(e) = delete(http, channel_id, previous).await
            {
                tracing::error!("Failed to delete previous ephemeral response: {e:#}");
            }

            if let EphemeralRef::Message(sent_id) = sent {
                for response in attached.into_iter().rev() {
                    queue.push_front((sent_id, response));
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

async fn execute(
    http: &serenity::Http,
    channel_id: serenity::ChannelId,
    target: serenity::MessageId,
    action: Action,
) -> anyhow::Result<(EphemeralRef, Vec<Response>)> {
    match action {
        Action::Message(message) => {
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
            Ok((EphemeralRef::Message(sent.id), message.attached))
        }
        Action::Reaction(emoji) => {
            channel_id
                .create_reaction(http, target, emoji.clone())
                .await?;
            Ok((
                EphemeralRef::Reaction {
                    message_id: target,
                    emoji,
                },
                Vec::new(),
            ))
        }
    }
}

async fn delete(
    http: &serenity::Http,
    channel_id: serenity::ChannelId,
    ephemeral: EphemeralRef,
) -> anyhow::Result<()> {
    match ephemeral {
        EphemeralRef::Message(message_id) => channel_id.delete_message(http, message_id).await?,
        EphemeralRef::Reaction { message_id, emoji } => {
            channel_id
                .delete_reaction(http, message_id, None, emoji)
                .await?
        }
    }
    Ok(())
}
