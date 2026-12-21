use super::executor::run;
use super::{HandlerBinding, IncomingMessage, MessageHandler};
use crate::audio::dj::segments::Completed;
use crate::state::Data;
use poise::serenity_prelude as serenity;
use serenity::model::id::GuildId;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Instant, SystemTime};
use tokio::sync::mpsc;

pub enum MessageHandlerCommand {
    Message(IncomingMessage),
    Add {
        guild_id: GuildId,
        name: String,
        handler: Box<dyn MessageHandler>,
    },
    Edit {
        guild_id: GuildId,
        name: String,
        handler: Box<dyn MessageHandler>,
    },
    Remove {
        guild_id: GuildId,
        name: String,
    },
}

pub struct MessageHandlerRunner {
    data: Data,
    http: Arc<serenity::Http>,
    channel_id: serenity::ChannelId,
    bindings: BTreeMap<String, HandlerBinding>,
    commands: mpsc::UnboundedReceiver<MessageHandlerCommand>,
}

impl MessageHandlerRunner {
    pub fn spawn(
        data: Data,
        http: Arc<serenity::Http>,
        channel_id: serenity::ChannelId,
        bindings: BTreeMap<String, HandlerBinding>,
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
            .values()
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
                for binding in self.bindings.values_mut() {
                    let responses = binding.handler.handle(&incoming);
                    let ready = binding.extract_ready(incoming.message_id, responses);
                    run(&self.http, self.channel_id, binding, ready).await;
                }
            }
            MessageHandlerCommand::Add {
                guild_id,
                name,
                handler,
            } => {
                self.bindings.entry(name).or_insert(HandlerBinding {
                    guild_id,
                    handler,
                    ephemeral_message: None,
                    pending: Vec::new(),
                });
            }
            MessageHandlerCommand::Edit {
                guild_id,
                name,
                handler,
            } => {
                if let Some(binding) = self.bindings.get_mut(&name)
                    && binding.guild_id == guild_id
                {
                    binding.handler = handler;
                }
            }
            MessageHandlerCommand::Remove { guild_id, name } => {
                if self
                    .bindings
                    .get(&name)
                    .is_some_and(|binding| binding.guild_id == guild_id)
                {
                    self.bindings.remove(&name);
                }
            }
        }
    }

    async fn run_due(&mut self) {
        for binding in self.bindings.values_mut() {
            let due = binding.get_ready_actions();
            run(&self.http, self.channel_id, binding, due).await;
        }
    }
}
