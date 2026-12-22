# Metrics Implementation

This document describes the metrics instrumentation added to the Discord bot.

## Overview

The bot emits OpenTelemetry metrics in OTLP format via HTTP to Grafana Cloud (or any compatible OTLP endpoint) every 30 seconds, and serves them for pulling in Prometheus format.

## Configuration

Set the following environment variables to enable metrics:

```bash
# Grafana Cloud OTLP endpoint (adjust region as needed)
GRAFANA_METRICS_URL=https://otlp-gateway-prod-us-central-0.grafana.net/otlp/v1/metrics

# Your Grafana Cloud API key
GRAFANA_API_KEY=your_grafana_cloud_api_key
```

If these environment variables are not set, the bot does not push metrics. The Prometheus endpoint below still works.

## Prometheus endpoint

The bot always serves its metrics in Prometheus text format at `GET /metrics` on the web port (`WEB_PORT`), whether or not the Grafana push is configured. A Prometheus-compatible scraper can pull from it.

The endpoint has no authentication, like the rest of the web port.

The Prometheus names follow Prometheus conventions: dots become underscores, counters end in `_total`, and a known unit adds a suffix (for example `_seconds`). Every series has an `otel_scope_name` label, and `target_info` carries the resource attributes.

## Metrics Collected

### DJ State Metrics

- **dj_state_transitions** (counter): Number of DJ state transitions
  - Labels: `guild_id`, `from_state`, `to_state`
  
- **schedule_triggers** (counter): Number of schedule triggers sent to the DJ
  - Labels: `guild_id`, `schedule`, `command` (the command type)

- **schedule_runner_ticks** (counter): Wakeups of the schedule runner loop, at least one a minute while the runner is alive
  - Labels: `kind` (what woke the runner: `deadline`, `change` or `max_sleep`)

- **dj_state_duration** (histogram): Time spent in each DJ state (in seconds)
  - Labels: `guild_id`, `state`, and `signal_preset` (only when the state has a signal preset)
  - Recorded states: `track`, `tts_message`, `noise`
  - Idle time is recorded as `noise` without a `signal_preset` label

### Messager Metrics

- **messager_commands** (counter): Commands handled by messager runners, counted once per runner
  - Labels: `guild_id`, `messager_type`, `command_type` (`message` or `activate`)

- **messager_responses** (counter): Messager response actions that fired
  - Labels: `guild_id`, `messager_type`, `response_type` (`message`, `edit_message`, `add_reaction`, `remove_reaction`, or the bot command name), `response_style` (`immediate` for a response run as soon as its trigger arrived, `delayed` for one that waited out a delay, `chained` for one an earlier action queued to run right after it)

### TTS Message Metrics

- **tts_message_loops** (histogram): Number of loops for TTS messages
  - Labels: `guild_id`, `encoding`

### System Metrics

- **bot_heartbeat** (counter): Bot liveness heartbeat (incremented every 60 seconds)
  - No labels

- **active_voice_connections** (gauge): Number of active voice connections
  - No labels

- **active_audio_streams** (gauge): Number of connected browser audio streams
  - No labels

- **active_websockets** (gauge): Number of connected websockets
  - No labels

## Implementation Details

The metrics implementation:

1. Uses the `opentelemetry` and `opentelemetry-otlp` crates
2. Exports metrics via HTTP using the OTLP protocol
3. Sends metrics to Grafana Cloud every 30 seconds via a periodic reader
4. Includes resource attributes: `service.name=radio-bot`, `service.version=<build_number>`

## Example Grafana Queries

Here are some example PromQL queries you can use in Grafana:

### DJ State Transitions
```promql
rate(dj_state_transitions_total[5m])
```

### Average DJ State Duration
```promql
rate(dj_state_duration_sum[5m]) / rate(dj_state_duration_count[5m])
```

### Bot Uptime (via heartbeats)
```promql
increase(bot_heartbeat_total[1h])
```

## Troubleshooting

If metrics are not appearing in Grafana Cloud:

1. Verify the `GRAFANA_METRICS_URL` and `GRAFANA_API_KEY` environment variables are set correctly
2. Check the bot logs for metrics initialization messages
3. Ensure the Grafana Cloud endpoint URL is correct for your region
4. Verify your API key has the necessary permissions

The bot will log the following on startup if metrics are configured:
```
INFO Initializing metrics with OTLP HTTP exporter
INFO Metrics initialized successfully
```

If not configured, you'll see:
```
INFO Metrics push not configured (GRAFANA_METRICS_URL and GRAFANA_API_KEY not set)
```
