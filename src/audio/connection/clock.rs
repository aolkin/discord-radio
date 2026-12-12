use crate::audio::processor::ProcessorRef;
use crate::logging::guild_span;
use serenity::model::id::GuildId;
use std::time::Duration;
use tokio::task::JoinHandle;
use tokio::time::MissedTickBehavior;
use tracing::Instrument;

const CHUNK_DURATION: Duration = Duration::from_millis(20);

pub struct AudioClock {
    task: JoinHandle<()>,
}

impl AudioClock {
    pub fn start(guild_id: GuildId, processor: ProcessorRef) -> Self {
        tracing::info!("Starting the audio clock");
        let task = tokio::spawn(
            async move {
                let mut interval = tokio::time::interval(CHUNK_DURATION);
                interval.set_missed_tick_behavior(MissedTickBehavior::Burst);
                loop {
                    interval.tick().await;
                    processor.write().await.process_next_chunk();
                }
            }
            .instrument(guild_span!(root "audio_clock", guild_id)),
        );
        Self { task }
    }

    pub async fn stop(mut self) {
        self.task.abort();
        let _ = (&mut self.task).await;
        tracing::info!("Stopped the audio clock");
    }
}

impl Drop for AudioClock {
    fn drop(&mut self) {
        self.task.abort();
    }
}
