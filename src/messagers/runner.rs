use super::{Action, ButtonPress, IncomingMessage, MessagerBinding, NO_MESSAGE, Response};
use crate::audio::dj::segments::Completed;
use crate::state::Data;
use anyhow::Context as _;
use poise::serenity_prelude as serenity;
use std::collections::VecDeque;
use std::time::{Instant, SystemTime};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;

pub enum MessagerCommand {
    Message(IncomingMessage),
    Press(ButtonPress),
    Activate(bool),
    Configure(serde_json::Value, oneshot::Sender<anyhow::Result<()>>),
}

impl From<IncomingMessage> for MessagerCommand {
    fn from(message: IncomingMessage) -> Self {
        Self::Message(message)
    }
}

impl From<ButtonPress> for MessagerCommand {
    fn from(press: ButtonPress) -> Self {
        Self::Press(press)
    }
}

impl MessagerCommand {
    fn name(&self) -> &'static str {
        match self {
            Self::Message(_) => "message",
            Self::Press(_) => "press",
            Self::Activate(_) => "activate",
            Self::Configure(..) => "configure",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MessagerStatus {
    pub active: bool,
    pub state: serde_json::Value,
}

pub struct MessagerHandle {
    pub guild_id: serenity::GuildId,
    pub commands: mpsc::UnboundedSender<MessagerCommand>,
    pub task: JoinHandle<()>,
    pub status: watch::Receiver<MessagerStatus>,
}

pub struct MessagerRunner {
    data: Data,
    binding: MessagerBinding,
    commands: mpsc::UnboundedReceiver<MessagerCommand>,
    saved_games: broadcast::Receiver<String>,
    status: watch::Sender<MessagerStatus>,
}

impl MessagerRunner {
    pub fn spawn(data: Data, mut binding: MessagerBinding) -> MessagerHandle {
        let guild_id = binding.guild_id;
        let saved_games = data.games.subscribe();
        update_game(data, &mut binding);
        let (sender, commands) = mpsc::unbounded_channel();
        let (status, receiver) = watch::channel(MessagerStatus::default());
        let task = tokio::spawn(
            Self {
                data,
                binding,
                commands,
                saved_games,
                status,
            }
            .run(),
        );
        MessagerHandle {
            guild_id,
            commands: sender,
            task,
            status: receiver,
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
                self.status.send_replace(MessagerStatus {
                    active: self.binding.active,
                    state,
                });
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
            let (ready, style) = tokio::select! {
                command = self.commands.recv() => match command {
                    Some(command) => (self.command(command), "immediate"),
                    None => return,
                },
                () = saved(&mut self.saved_games, self.binding.handler.game_name()) => {
                    update_game(self.data, &mut self.binding);
                    continue;
                }
                () = deadline => (self.binding.get_ready_actions(), "delayed"),
            };
            let mut queue: VecDeque<_> = ready
                .into_iter()
                .map(|(target, action)| (target, action, style))
                .collect();
            while let Some((target, action, style)) = queue.pop_front() {
                let kind = action.kind();
                crate::metrics::record_messager_response(
                    self.binding.guild_id.get(),
                    self.binding.handler.typetag_name(),
                    kind,
                    style,
                );
                match self.binding.execute(self.data, target, action).await {
                    Ok(chained) => queue.extend(
                        chained
                            .into_iter()
                            .map(|(target, action)| (target, action, "chained")),
                    ),
                    Err(e) => {
                        crate::metrics::record_messager_action_failure(
                            self.binding.guild_id.get(),
                            self.binding.handler.typetag_name(),
                            kind,
                        );
                        tracing::error!("Failed to run messager action: {e:#}");
                    }
                }
            }
        }
    }

    fn configure(&mut self, config: serde_json::Value) -> anyhow::Result<Vec<Response>> {
        let guild = self
            .data
            .cache
            .get()
            .and_then(|cache| cache.guild(self.binding.guild_id))
            .context("the bot has not loaded this server yet")?;
        self.binding.handler.configure(config, &guild)
    }

    fn command(&mut self, command: MessagerCommand) -> VecDeque<(serenity::MessageId, Action)> {
        crate::metrics::record_messager_command(
            self.binding.guild_id.get(),
            self.binding.handler.typetag_name(),
            command.name(),
        );
        match command {
            MessagerCommand::Activate(active) => self.binding.activate(active),
            MessagerCommand::Configure(config, reply) => match self.configure(config) {
                Ok(responses) => {
                    let _ = reply.send(Ok(()));
                    self.binding
                        .extract_ready(serenity::MessageId::new(1), responses)
                }
                Err(e) => {
                    let _ = reply.send(Err(e));
                    VecDeque::new()
                }
            },
            MessagerCommand::Message(_) | MessagerCommand::Press(_) if !self.binding.active => {
                VecDeque::new()
            }
            MessagerCommand::Message(incoming) => {
                let responses = self.binding.handler.handle(&incoming);
                self.binding.extract_ready(incoming.message_id, responses)
            }
            MessagerCommand::Press(press) => {
                let responses = self.binding.handler.button_pressed(&press);
                self.binding.extract_ready(NO_MESSAGE, responses)
            }
        }
    }
}

async fn saved(saved_games: &mut broadcast::Receiver<String>, game: Option<&str>) {
    while saved_games
        .recv()
        .await
        .is_ok_and(|name| Some(name.as_str()) != game)
    {}
}

fn update_game(data: Data, binding: &mut MessagerBinding) {
    let games = &data.games;
    let game = binding.handler.game_name().and_then(|name| games.get(name));
    if let Some(game) = game
        && let Err(e) = binding.update_game(game)
    {
        tracing::error!("Failed to update the rules of a running game: {e:#}");
    }
}
