use crate::messagers::{
    ButtonPress, IncomingMessage, Mention, MessagerCommand, MessagerSelection, RepliedTo,
    submitted_text, text_box,
};
use crate::state::{Data, MessageActivity, MessageRole};
use anyhow::Context as _;
use poise::serenity_prelude as serenity;

pub struct Handler {
    pub data: Data,
}

fn get_channel_name(
    guild: &serenity::Guild,
    channel_id: serenity::ChannelId,
) -> (Option<String>, Option<String>) {
    if let Some(channel) = guild.channels.get(&channel_id) {
        return (Some(channel.name.clone()), None);
    }

    let Some(thread) = guild.threads.iter().find(|thread| thread.id == channel_id) else {
        return (None, None);
    };
    let parent_name = thread
        .parent_id
        .and_then(|parent_id| guild.channels.get(&parent_id))
        .map(|parent| parent.name.clone());
    (parent_name, Some(thread.name.clone()))
}

fn get_author_roles(
    guild: Option<&serenity::Guild>,
    member: &serenity::PartialMember,
) -> Vec<(u64, Option<String>)> {
    member
        .roles
        .iter()
        .map(|role_id| {
            let name = guild
                .and_then(|guild| guild.roles.get(role_id))
                .map(|role| role.name.clone());
            (role_id.get(), name)
        })
        .collect()
}

impl Handler {
    async fn apply_auto_mode(
        &self,
        ctx: &serenity::Context,
        guild_id: serenity::GuildId,
        old: Option<&serenity::VoiceState>,
        new: &serenity::VoiceState,
    ) {
        let Some(auto_channel) = self.data.auto_voice_channel(guild_id).await else {
            return;
        };
        if new.member.as_ref().is_some_and(|member| member.user.bot) {
            return;
        }
        let current_channel = self.data.get_voice_channel_id(guild_id).await;
        match current_channel {
            None if new.channel_id == Some(auto_channel) => {
                tracing::info!("Auto mode joining voice channel {auto_channel}");
                if let Err(e) = self.data.join_voice_channel(guild_id, auto_channel).await {
                    tracing::error!("Auto mode failed to join voice channel: {e:#}");
                }
            }
            Some(current) if old.and_then(|old| old.channel_id) == Some(current) => {
                let listeners = {
                    let Some(guild) = ctx.cache.guild(guild_id) else {
                        return;
                    };
                    guild
                        .voice_states
                        .values()
                        .filter(|state| state.channel_id == Some(current))
                        .filter(|state| {
                            !state.member.as_ref().is_some_and(|member| member.user.bot)
                        })
                        .count()
                };
                if listeners == 0 {
                    tracing::info!("Auto mode leaving empty voice channel {current}");
                    self.data.leave_voice(guild_id).await;
                }
            }
            _ => {}
        }
    }

    /// A button of a direct message can belong to a messager of any channel.
    fn send_press(
        &self,
        guild_id: Option<serenity::GuildId>,
        channel_id: serenity::ChannelId,
        press: ButtonPress,
    ) -> anyhow::Result<()> {
        let selection = match guild_id {
            Some(_) => MessagerSelection::channel(channel_id),
            None => MessagerSelection::default(),
        };
        self.data
            .send_messager_command(selection, MessagerCommand::Press(press))
            .map(drop)
    }

    async fn button_pressed(
        &self,
        ctx: &serenity::Context,
        interaction: serenity::ComponentInteraction,
    ) -> anyhow::Result<()> {
        if let Some(text_box) =
            text_box(&interaction.data.custom_id, &interaction.message.components)
        {
            return interaction
                .create_response(ctx, serenity::CreateInteractionResponse::Modal(text_box))
                .await
                .context("opening a text box");
        }
        interaction
            .create_response(ctx, serenity::CreateInteractionResponse::Acknowledge)
            .await
            .context("acknowledging a button press")?;
        self.send_press(
            interaction.guild_id,
            interaction.channel_id,
            ButtonPress {
                button: interaction.data.custom_id,
                token: interaction.token,
                user_id: interaction.user.id,
                text: None,
            },
        )
    }

    async fn text_submitted(
        &self,
        ctx: &serenity::Context,
        interaction: serenity::ModalInteraction,
    ) -> anyhow::Result<()> {
        interaction
            .create_response(ctx, serenity::CreateInteractionResponse::Acknowledge)
            .await
            .context("acknowledging a submitted text")?;
        self.send_press(
            interaction.guild_id,
            interaction.channel_id,
            ButtonPress {
                button: interaction.data.custom_id,
                token: interaction.token,
                user_id: interaction.user.id,
                text: submitted_text(interaction.data.components),
            },
        )
    }
}

#[serenity::async_trait]
impl serenity::EventHandler for Handler {
    async fn ready(&self, ctx: serenity::Context, ready: serenity::Ready) {
        tracing::info!("{} is connected!", ready.user.name);
        crate::http().set_application_id(ready.application.id);

        // Set the context for the activity manager
        self.data.activity_manager.set_context(ctx.clone()).await;

        // Restore activity state from disk
        if let Err(e) = self.data.activity_manager.restore_from_disk().await {
            tracing::error!("Failed to restore activity state: {e:#}");
        }

        if let Err(e) = crate::startup::restore_multitrack_playback(self.data).await {
            tracing::error!("Failed to restore multitrack playback: {e:#}");
        }

        if let Err(e) = crate::startup::restore_voice_channels(self.data).await {
            tracing::error!("Failed to restore voice channels: {e:#}");
        }

        if let Err(e) = crate::startup::restore_messagers(self.data).await {
            tracing::error!("Failed to restore messagers: {e:#}");
        }

        let _ = self.data.restored.set(());
    }

    async fn message(&self, ctx: serenity::Context, msg: serenity::Message) {
        if msg.author.bot {
            return;
        }

        let bot_id = ctx.cache.current_user().id;
        let replied_to = match &msg.referenced_message {
            None => RepliedTo::None,
            Some(referenced) if referenced.author.id == bot_id => RepliedTo::Bot,
            Some(referenced) => RepliedTo::User(referenced.author.id),
        };
        if msg.guild_id.is_some() && !msg.mentions.iter().any(|user| user.id == bot_id) {
            return;
        }

        let (channel_name, thread_name, roles) = {
            let guild = msg.guild_id.and_then(|guild_id| ctx.cache.guild(guild_id));
            let guild = guild.as_deref();
            let (channel_name, thread_name) = guild.map_or((None, None), |guild| {
                get_channel_name(guild, msg.channel_id)
            });
            let roles = msg
                .member
                .as_ref()
                .map_or_else(Vec::new, |member| get_author_roles(guild, member));
            (channel_name, thread_name, roles)
        };

        tracing::info!(
            guild_id = msg.guild_id.map(|id| id.get()),
            channel_id = msg.channel_id.get(),
            channel_name = ?channel_name,
            thread_name = ?thread_name,
            author_id = msg.author.id.get(),
            author = %msg.author.name,
            roles = ?roles,
            content = %msg.content,
            "Received message for bot"
        );

        if let Some(guild_id) = msg.guild_id {
            self.data
                .log_message_activity(
                    guild_id.get(),
                    MessageActivity {
                        channel_name,
                        thread_name,
                        author_id: msg.author.id.get(),
                        author: msg.author.name.clone(),
                        roles: roles
                            .into_iter()
                            .map(|(id, name)| MessageRole { id, name })
                            .collect(),
                        content: msg.content.clone(),
                    },
                )
                .await;
        }

        let mut content = msg.content.clone();
        let first_bot_mention = [format!("<@{bot_id}>"), format!("<@!{bot_id}>")]
            .iter()
            .filter_map(|token| content.find(token.as_str()).map(|at| (at, token.len())))
            .min();
        if let Some((at, len)) = first_bot_mention {
            content.replace_range(at..at + len, "");
        }
        let content = serenity::content_safe(
            &ctx.cache,
            content,
            &serenity::ContentSafeOptions::default(),
            &msg.mentions,
        );
        let mentions = msg
            .mentions
            .iter()
            .filter(|user| user.id != bot_id)
            .map(|user| Mention::User(user.id))
            .chain(msg.mention_roles.iter().map(|id| Mention::Role(*id)))
            .chain(
                msg.mention_channels
                    .iter()
                    .map(|channel| Mention::Channel(channel.id)),
            )
            .collect();
        let author_roles = msg
            .member
            .as_ref()
            .map_or_else(Vec::new, |member| member.roles.clone());
        if let Err(e) = self.data.send_messager_command(
            MessagerSelection::channel(msg.channel_id),
            MessagerCommand::Message(IncomingMessage {
                message_id: msg.id,
                author_id: msg.author.id,
                author_roles,
                raw_content: msg.content,
                content,
                mentions,
                replied_to,
            }),
        ) {
            tracing::error!("Failed to dispatch a message to messagers: {e:#}");
        }
    }

    async fn interaction_create(&self, ctx: serenity::Context, interaction: serenity::Interaction) {
        let result = match interaction {
            serenity::Interaction::Component(interaction) => {
                self.button_pressed(&ctx, interaction).await
            }
            serenity::Interaction::Modal(interaction) => {
                self.text_submitted(&ctx, interaction).await
            }
            _ => return,
        };
        if let Err(e) = result {
            tracing::error!("Failed to handle a button press: {e:#}");
        }
    }

    #[tracing::instrument(skip_all, fields(guild_id = new.guild_id.map(|id| id.get())))]
    async fn voice_state_update(
        &self,
        ctx: serenity::Context,
        old: Option<serenity::VoiceState>,
        new: serenity::VoiceState,
    ) {
        // Only track voice state changes for channels we're connected to
        let guild_id = match new.guild_id {
            Some(id) => id,
            None => return,
        };

        let user_id = new.user_id;
        if user_id == ctx.cache.current_user().id {
            if let Some(saved_channel) = self.data.saved_voice_channel(guild_id).await {
                match new.channel_id {
                    None => {
                        tracing::info!("Bot was disconnected from voice, cleaning up");
                        self.data.leave_voice(guild_id).await;
                    }
                    Some(channel_id) if channel_id != saved_channel => {
                        tracing::info!("Bot was moved to voice channel {}", channel_id);
                        if let Err(e) = self
                            .data
                            .state_store
                            .save_voice_channel(guild_id, channel_id)
                            .await
                        {
                            tracing::error!("Failed to save voice channel: {e:#}");
                        }
                    }
                    Some(_) => {}
                }
            }
            return;
        }

        self.apply_auto_mode(&ctx, guild_id, old.as_ref(), &new)
            .await;

        if self.data.get_voice_channel_id(guild_id).await.is_none() {
            return;
        }

        // Get user information
        let member = new.member.as_ref();
        let username = member.map(|m| m.user.name.clone()).unwrap_or_default();
        let nickname = member.and_then(|m| m.nick.clone());

        match (old.and_then(|o| o.channel_id), new.channel_id) {
            (None, Some(channel_id)) => {
                tracing::info!("User {} joined voice channel {}", user_id, channel_id);

                // Log the join event
                self.data
                    .log_member_activity(
                        guild_id.get(),
                        user_id.get(),
                        &username,
                        nickname.as_deref(),
                        "joined",
                        Some(channel_id.get()),
                    )
                    .await;
            }
            (Some(old_channel), None) => {
                tracing::info!("User {} left voice channel {}", user_id, old_channel);

                // Log the leave event
                self.data
                    .log_member_activity(
                        guild_id.get(),
                        user_id.get(),
                        &username,
                        nickname.as_deref(),
                        "left",
                        Some(old_channel.get()),
                    )
                    .await;
            }
            (Some(old_channel), Some(new_channel)) if old_channel != new_channel => {
                tracing::info!(
                    "User {} moved from voice channel {} to {}",
                    user_id,
                    old_channel,
                    new_channel
                );

                // Log the move event
                self.data
                    .log_member_activity(
                        guild_id.get(),
                        user_id.get(),
                        &username,
                        nickname.as_deref(),
                        "moved",
                        Some(new_channel.get()),
                    )
                    .await;
            }
            _ => {}
        }
    }
}
