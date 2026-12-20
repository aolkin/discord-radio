use super::executor::run;
use super::{HandlerBinding, IncomingMessage};
use crate::audio::dj::segments::Completed;
use crate::state::Data;
use poise::serenity_prelude as serenity;
use std::sync::Arc;
use std::time::{Instant, SystemTime};
use tokio::sync::mpsc;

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
                    let ready = binding.extract_ready(incoming.message_id, responses);
                    run(&self.http, self.channel_id, binding, ready).await;
                }
            }
        }
    }

    async fn run_due(&mut self) {
        let now = SystemTime::now();
        for binding in &mut self.bindings {
            let due = binding
                .pending
                .extract_if(.., |pending| pending.deadline <= now)
                .map(|pending| (pending.target, pending.action))
                .collect();
            run(&self.http, self.channel_id, binding, due).await;
        }
    }
}
