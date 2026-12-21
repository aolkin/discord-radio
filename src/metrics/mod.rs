use anyhow::Context;
use opentelemetry::{
    KeyValue,
    metrics::{Counter, Gauge, Histogram, Meter, MeterProvider as _, UpDownCounter},
};
use opentelemetry_otlp::{MetricExporter, WithExportConfig, WithHttpConfig};
use opentelemetry_sdk::{
    Resource,
    metrics::{PeriodicReader, SdkMeterProvider},
};
use prometheus::{Registry, TextEncoder};
use std::sync::OnceLock;
use std::time::Duration;

/// Metrics collector for the Discord bot
#[derive(Clone)]
pub struct BotMetrics {
    _meter: Meter,

    // DJ state metrics
    dj_state_transitions: Counter<u64>,
    dj_state_duration: Histogram<f64>,
    schedule_triggers: Counter<u64>,
    schedule_runner_ticks: Counter<u64>,
    schedule_trigger_failures: Counter<u64>,

    // Messager metrics
    messager_commands: Counter<u64>,
    messager_responses: Counter<u64>,
    messager_action_failures: Counter<u64>,
    discord_api_errors: Counter<u64>,

    // Audio generation metrics
    audio_drift: Histogram<f64>,
    audio_silent_chunks: Counter<u64>,

    // TTS message metrics
    tts_message_loops: Histogram<u64>,

    // File cache sweep metrics
    file_cache_sweep_duration: Histogram<f64>,
    file_cache_evictions: Counter<u64>,
    file_cache_bytes_freed: Counter<u64>,
    file_cache_skipped_in_use: Counter<u64>,
    file_cache_failures: Counter<u64>,

    // Liveness metric
    heartbeat: Counter<u64>,

    // Active state gauges
    active_voice_connections: Gauge<u64>,
    audio_streams: UpDownCounter<i64>,
    websockets: UpDownCounter<i64>,
}

impl BotMetrics {
    /// Create a new metrics instance with the given meter
    pub fn new(meter: Meter) -> Self {
        let dj_state_transitions = meter
            .u64_counter("dj_state_transitions")
            .with_description("Number of DJ state transitions")
            .with_unit("transitions")
            .build();

        let dj_state_duration = meter
            .f64_histogram("dj_state_duration")
            .with_boundaries(vec![
                0.1, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0,
                7200.0,
            ])
            .with_description("Duration spent in each DJ state")
            .with_unit("s")
            .build();

        let audio_drift = meter
            .f64_histogram("audio_drift")
            .with_boundaries(vec![
                0.04, 0.05, 0.06, 0.08, 0.1, 0.15, 0.25, 0.5, 1.0, 2.5, 5.0,
            ])
            .with_description("Drift of audio generation from real time at each drift event")
            .with_unit("s")
            .build();

        let audio_silent_chunks = meter
            .u64_counter("audio_silent_chunks")
            .with_description("Audio chunks replaced by silence because the processor was locked")
            .with_unit("chunks")
            .build();

        let schedule_triggers = meter
            .u64_counter("schedule_triggers")
            .with_description("Number of schedule triggers sent to the DJ")
            .with_unit("events")
            .build();

        let schedule_runner_ticks = meter
            .u64_counter("schedule_runner_ticks")
            .with_description("Wakeups of the schedule runner loop")
            .with_unit("ticks")
            .build();

        let schedule_trigger_failures = meter
            .u64_counter("schedule_trigger_failures")
            .with_description("Schedule triggers whose command failed to run")
            .with_unit("failures")
            .build();

        let messager_commands = meter
            .u64_counter("messager_commands")
            .with_description("Commands handled by messager runners")
            .with_unit("commands")
            .build();

        let messager_responses = meter
            .u64_counter("messager_responses")
            .with_description("Messager response actions that fired")
            .with_unit("responses")
            .build();

        let messager_action_failures = meter
            .u64_counter("messager_action_failures")
            .with_description("Messager response actions that failed to run")
            .with_unit("failures")
            .build();

        let discord_api_errors = meter
            .u64_counter("discord_api_errors")
            .with_description(
                "Discord API calls that failed and were logged, by operation and guild when known",
            )
            .with_unit("errors")
            .build();

        let tts_message_loops = meter
            .u64_histogram("tts_message_loops")
            .with_boundaries(vec![
                1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 15.0, 20.0, 30.0, 50.0,
            ])
            .with_description("Number of loops for TTS messages")
            .with_unit("loops")
            .build();

        let file_cache_sweep_duration = meter
            .f64_histogram("file_cache_sweep_duration")
            .with_boundaries(vec![
                0.000_001, 0.000_01, 0.000_1, 0.001, 0.01, 0.1, 0.5, 1.0, 5.0, 30.0,
            ])
            .with_description("Duration of each file cache sweep")
            .with_unit("s")
            .build();

        let file_cache_evictions = meter
            .u64_counter("file_cache_evictions")
            .with_description("Files evicted from the file cache")
            .with_unit("files")
            .build();

        let file_cache_bytes_freed = meter
            .u64_counter("file_cache_freed")
            .with_description("Bytes freed by evicting files from the file cache")
            .with_unit("bytes")
            .build();

        let file_cache_skipped_in_use = meter
            .u64_counter("file_cache_skipped_in_use")
            .with_description("Files a sweep skipped because they were in use")
            .with_unit("files")
            .build();

        let file_cache_failures = meter
            .u64_counter("file_cache_failures")
            .with_description("Failures to read or delete files during a file cache sweep")
            .with_unit("failures")
            .build();

        let heartbeat = meter
            .u64_counter("bot_heartbeat")
            .with_description("Bot liveness heartbeat")
            .with_unit("heartbeats")
            .build();

        let active_voice_connections = meter
            .u64_gauge("active_voice_connections")
            .with_description("Number of active voice connections")
            .with_unit("connections")
            .build();

        let audio_streams = meter
            .i64_up_down_counter("active_audio_streams")
            .with_description("Number of connected browser audio streams")
            .with_unit("connections")
            .build();
        audio_streams.add(0, &[]);

        let websockets = meter
            .i64_up_down_counter("active_websockets")
            .with_description("Number of connected websockets")
            .with_unit("connections")
            .build();
        websockets.add(0, &[]);

        Self {
            _meter: meter,
            dj_state_transitions,
            dj_state_duration,
            audio_drift,
            audio_silent_chunks,
            schedule_triggers,
            schedule_runner_ticks,
            schedule_trigger_failures,
            messager_commands,
            messager_responses,
            messager_action_failures,
            discord_api_errors,
            tts_message_loops,
            file_cache_sweep_duration,
            file_cache_evictions,
            file_cache_bytes_freed,
            file_cache_skipped_in_use,
            file_cache_failures,
            heartbeat,
            active_voice_connections,
            audio_streams,
            websockets,
        }
    }
}

pub fn record_dj_state_transition(guild_id: u64, from_state: &str, to_state: &str) {
    if let Some(metrics) = METRICS.get() {
        metrics.dj_state_transitions.add(
            1,
            &[
                KeyValue::new("guild_id", guild_id.to_string()),
                KeyValue::new("from_state", from_state.to_string()),
                KeyValue::new("to_state", to_state.to_string()),
            ],
        );
    }
}

pub fn record_dj_state_duration(
    guild_id: u64,
    state: &str,
    signal_preset: Option<&str>,
    duration: Duration,
) {
    if let Some(metrics) = METRICS.get() {
        let mut attributes = vec![
            KeyValue::new("guild_id", guild_id.to_string()),
            KeyValue::new("state", state.to_string()),
        ];
        if let Some(signal_preset) = signal_preset {
            attributes.push(KeyValue::new("signal_preset", signal_preset.to_string()));
        }
        metrics
            .dj_state_duration
            .record(duration.as_secs_f64(), &attributes);
    }
}

pub fn record_schedule_trigger(guild_id: u64, schedule: &str, command: &str) {
    if let Some(metrics) = METRICS.get() {
        metrics.schedule_triggers.add(
            1,
            &[
                KeyValue::new("guild_id", guild_id.to_string()),
                KeyValue::new("schedule", schedule.to_string()),
                KeyValue::new("command", command.to_string()),
            ],
        );
    }
}

pub fn record_schedule_runner_tick(kind: &str) {
    if let Some(metrics) = METRICS.get() {
        metrics
            .schedule_runner_ticks
            .add(1, &[KeyValue::new("kind", kind.to_string())]);
    }
}

pub fn record_schedule_trigger_failure(guild_id: u64, schedule: &str, command: &str) {
    if let Some(metrics) = METRICS.get() {
        metrics.schedule_trigger_failures.add(
            1,
            &[
                KeyValue::new("guild_id", guild_id.to_string()),
                KeyValue::new("schedule", schedule.to_string()),
                KeyValue::new("command", command.to_string()),
            ],
        );
    }
}

pub fn record_messager_action_failure(guild_id: u64, messager_type: &str, response_type: &str) {
    if let Some(metrics) = METRICS.get() {
        metrics.messager_action_failures.add(
            1,
            &[
                KeyValue::new("guild_id", guild_id.to_string()),
                KeyValue::new("messager_type", messager_type.to_string()),
                KeyValue::new("response_type", response_type.to_string()),
            ],
        );
    }
}

pub fn record_discord_api_error(guild_id: Option<u64>, operation: &str) {
    if let Some(metrics) = METRICS.get() {
        let mut attributes = vec![KeyValue::new("operation", operation.to_string())];
        if let Some(guild_id) = guild_id {
            attributes.push(KeyValue::new("guild_id", guild_id.to_string()));
        }
        metrics.discord_api_errors.add(1, &attributes);
    }
}
pub fn record_messager_command(guild_id: u64, messager_type: &str, command_type: &str) {
    if let Some(metrics) = METRICS.get() {
        metrics.messager_commands.add(
            1,
            &[
                KeyValue::new("guild_id", guild_id.to_string()),
                KeyValue::new("messager_type", messager_type.to_string()),
                KeyValue::new("command_type", command_type.to_string()),
            ],
        );
    }
}

pub fn record_messager_response(
    guild_id: u64,
    messager_type: &str,
    response_type: &str,
    response_style: &str,
) {
    if let Some(metrics) = METRICS.get() {
        metrics.messager_responses.add(
            1,
            &[
                KeyValue::new("guild_id", guild_id.to_string()),
                KeyValue::new("messager_type", messager_type.to_string()),
                KeyValue::new("response_type", response_type.to_string()),
                KeyValue::new("response_style", response_style.to_string()),
            ],
        );
    }
}

pub fn record_audio_drift(guild_id: u64, drift: Duration) {
    if let Some(metrics) = METRICS.get() {
        let attributes = [KeyValue::new("guild_id", guild_id.to_string())];
        metrics.audio_drift.record(drift.as_secs_f64(), &attributes);
    }
}

pub fn record_audio_silent_chunk(guild_id: u64) {
    if let Some(metrics) = METRICS.get() {
        metrics
            .audio_silent_chunks
            .add(1, &[KeyValue::new("guild_id", guild_id.to_string())]);
    }
}

pub fn record_tts_message_loops(guild_id: u64, encoding: &str, loops: u64) {
    if let Some(metrics) = METRICS.get() {
        metrics.tts_message_loops.record(
            loops,
            &[
                KeyValue::new("guild_id", guild_id.to_string()),
                KeyValue::new("encoding", encoding.to_string()),
            ],
        );
    }
}

pub fn record_file_cache_sweep(duration_secs: f64, stats: &crate::bucket::cache::SweepStats) {
    if let Some(metrics) = METRICS.get() {
        metrics.file_cache_sweep_duration.record(duration_secs, &[]);
        for (reason, count) in [("expired", stats.expired), ("size_cap", stats.size_capped)] {
            metrics
                .file_cache_evictions
                .add(count, &[KeyValue::new("reason", reason)]);
        }
        metrics.file_cache_bytes_freed.add(stats.bytes_freed, &[]);
        metrics
            .file_cache_skipped_in_use
            .add(stats.skipped_in_use, &[]);
        for (kind, count) in [
            ("delete", stats.delete_failures),
            ("read", stats.read_failures),
        ] {
            metrics
                .file_cache_failures
                .add(count, &[KeyValue::new("kind", kind)]);
        }
    }
}

/// Initialize metrics with a Prometheus pull reader, plus an OTLP HTTP push reader when `push` is set
pub fn init_metrics(
    push: Option<(String, String)>,
) -> anyhow::Result<(SdkMeterProvider, &'static BotMetrics)> {
    let registry = Registry::new();
    let prometheus_reader = opentelemetry_prometheus::exporter()
        .with_registry(registry.clone())
        .build()
        .context("building prometheus exporter")?;

    let mut builder = SdkMeterProvider::builder().with_reader(prometheus_reader);

    if let Some((metrics_url, api_key)) = push {
        tracing::info!("Initializing metrics with OTLP HTTP exporter");

        let exporter = MetricExporter::builder()
            .with_http()
            .with_endpoint(&metrics_url)
            .with_headers(
                [("Authorization".to_string(), format!("Basic {}", api_key))]
                    .into_iter()
                    .collect(),
            )
            .with_timeout(Duration::from_secs(10))
            .build()
            .context("building metrics exporter")?;

        let metrics_interval_secs = std::env::var("METRICS_INTERVAL_SECONDS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(30);

        tracing::info!(
            "Metrics collection interval: {} seconds",
            metrics_interval_secs
        );

        let reader = PeriodicReader::builder(exporter)
            .with_interval(Duration::from_secs(metrics_interval_secs))
            .build();
        builder = builder.with_reader(reader);
    }

    let provider = builder
        .with_resource(
            Resource::builder()
                .with_attributes([
                    KeyValue::new("service.name", "radio-bot"),
                    KeyValue::new("service.version", env!("BUILD_VERSION")),
                ])
                .build(),
        )
        .build();

    let meter = provider.meter("radio-bot");
    #[cfg(target_os = "linux")]
    crate::jemalloc::register_metrics(&meter);
    let metrics = METRICS.get_or_init(|| BotMetrics::new(meter));
    let _ = REGISTRY.set(registry);

    tracing::info!("Metrics initialized successfully");
    Ok((provider, metrics))
}

static REGISTRY: OnceLock<Registry> = OnceLock::new();

pub fn render_prometheus() -> Option<anyhow::Result<String>> {
    let registry = REGISTRY.get()?;
    Some(
        TextEncoder::new()
            .encode_to_string(&registry.gather())
            .context("encoding prometheus metrics"),
    )
}

static METRICS: OnceLock<BotMetrics> = OnceLock::new();

pub struct ConnectionGuard(UpDownCounter<i64>);

impl ConnectionGuard {
    fn new(counter: &UpDownCounter<i64>) -> Self {
        counter.add(1, &[]);
        Self(counter.clone())
    }
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        self.0.add(-1, &[]);
    }
}

pub fn track_audio_stream() -> Option<ConnectionGuard> {
    METRICS
        .get()
        .map(|metrics| ConnectionGuard::new(&metrics.audio_streams))
}

pub fn track_websocket() -> Option<ConnectionGuard> {
    METRICS
        .get()
        .map(|metrics| ConnectionGuard::new(&metrics.websockets))
}

/// Start the heartbeat task that sends a liveness metric every minute
pub fn start_heartbeat_task(metrics: &'static BotMetrics) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        loop {
            interval.tick().await;
            metrics.heartbeat.add(1, &[]);
        }
    });
}

/// Start a task to periodically update gauge metrics
pub fn start_gauge_update_task(bot_state: crate::state::Data) {
    let Some(metrics) = METRICS.get() else {
        return;
    };
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        loop {
            interval.tick().await;

            let guild_count = bot_state.voice_connection_count().await as u64;
            metrics.active_voice_connections.record(guild_count, &[]);
        }
    });
}
