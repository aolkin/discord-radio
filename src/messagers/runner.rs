use super::{Action, IncomingMessage, MessagerBinding, Response};
use crate::audio::dj::segments::Completed;
use crate::state::Data;
use poise::serenity_prelude as serenity;
use serenity::MessageId;
use std::collections::VecDeque;
use std::time::{Instant, SystemTime};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

#[derive(Clone)]
pub enum MessagerCommand {
    Message(IncomingMessage),
    Created,
}

pub struct MessagerHandle {
    pub guild_id: serenity::GuildId,
    pub commands: mpsc::UnboundedSender<MessagerCommand>,
    pub task: JoinHandle<()>,
    pub state: watch::Receiver<serde_json::Value>,
}

pub struct MessagerRunner {
    data: Data,
    binding: MessagerBinding,
    commands: mpsc::UnboundedReceiver<MessagerCommand>,
    state: watch::Sender<serde_json::Value>,
}

impl MessagerRunner {
    pub fn spawn(data: Data, binding: MessagerBinding) -> MessagerHandle {
        let guild_id = binding.guild_id;
        let (sender, commands) = mpsc::unbounded_channel();
        let (state, receiver) = watch::channel(serde_json::Value::Null);
        let task = tokio::spawn(
            Self {
                data,
                binding,
                commands,
                state,
            }
            .run(),
        );
        MessagerHandle {
            guild_id,
            commands: sender,
            task,
            state: receiver,
        }
    }

    fn next_deadline(&self) -> Completed {
        self.binding
            .pending
            .iter()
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

    fn publish_state(&self) {
        match serde_json::to_value(&self.binding.handler) {
            Ok(state) => {
                self.state.send_replace(state);
            }
            Err(e) => tracing::error!("Failed to publish messager state: {e:#}"),
        }
    }

    async fn run(mut self) {
        loop {
            self.publish_state();
            if let Err(e) = self.data.state_store.save_messager(&self.binding).await {
                tracing::error!("Failed to save messager: {e:#}");
            }
            let deadline = self.next_deadline();
            let mut ready = tokio::select! {
                command = self.commands.recv() => match command {
                    Some(command) => self.command(command),
                    None => return,
                },
                () = deadline => self.binding.get_ready_actions(),
            };
            while let Some((target, action)) = ready.pop_front() {
                match self.binding.execute(self.data, target, action).await {
                    Ok(mut chained) => {
                        chained.append(&mut ready);
                        ready = chained;
                    }
                    Err(e) => tracing::error!("Failed to run messager action: {e:#}"),
                }
            }
        }
    }

    fn command(&mut self, command: MessagerCommand) -> VecDeque<(serenity::MessageId, Action)> {
        match command {
            MessagerCommand::Created => {
                let responses = self
                    .binding
                    .handler
                    .initial_messages()
                    .into_iter()
                    .map(|(message, delay)| Response {
                        action: Action::Message(message),
                        delay,
                    })
                    .collect();
                self.binding.extract_ready(MessageId::new(1), responses)
            }
            MessagerCommand::Message(incoming) => {
                let responses = self.binding.handler.handle(&incoming);
                self.binding.extract_ready(incoming.message_id, responses)
            }
        }
    }
}
