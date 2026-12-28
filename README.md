# Discord Radio

A Discord bot that broadcasts an automated radio station into a voice channel. It is built with Rust, Serenity, and Songbird.

## Features

- Broadcast an automated "radio station" into a Discord voice channel.
- Shuffle across uploaded audio files with repeat avoidance.
- Set each playlist's `playback` in the DJ config: `single` (default) plays one entry per pick, and `all` plays every entry once before the DJ picks another playlist. With `order: weighted`, `all` plays entries by weight, skipping those already played; with `order: sequential`, it plays them in file order and ignores weight; with `order: shuffle`, it plays them in random order and ignores weight.
- Play messages as TTS: read-aloud voicing of their hexadecimal ASCII encoding, as morse code, or with a custom encoding.
- Add static and signal processing to simulate an intermittent or weak connection.
- Dynamically update the voice channel status based on the currently playing segment.
- Post "announcements" to text channels at the start of selected segments.
- Run message games in text channels: a hidden message game, and rules games, which are made of settings, vars and rules. The portal's API places a rules game in a channel.
- Set an auto mode channel per server in the portal. The bot joins that channel when a person joins it, and leaves when the last person leaves the channel the bot is in.

## Requirements

- Rust 1.100 or later
- [Bun](https://bun.sh), to build the web portal
- `cmake`, `libopus-dev`, and `pkg-config`

On Ubuntu or Debian:

```bash
sudo apt update && sudo apt install -y cmake libopus-dev pkg-config
```

## Build and run

```bash
(cd portal && bun install && bunx --bun vite build)
cargo build --release
./target/release/radio-bot <content_path>
```

`<content_path>` is the directory that holds the bot's content.

`./target/release/radio-bot --version` prints the build number and commit hash.

To deploy on Kubernetes, see [charts/discord-radio/README.md](charts/discord-radio/README.md).

## Configuration

Set these in the environment or in a `.env` file.

| Variable | Default | Purpose |
| --- | --- | --- |
| `DISCORD_TOKEN` | required | Discord bot token |
| `WEB_PORT` | `3000` | Port of the web portal |
| `PUBLIC_PORT` | `3001` | Port of the public, unauthenticated pages, such as the visualizer Activity |
| `BOT_NAME` | `Discord Bot Portal` | Portal heading and tab title |
| `DISCORD_CLIENT_ID` | empty | Discord client ID, for the visualizer Activity |
| `RUST_LOG` | `info` | Log filter |

An audio folder can be a local path under `<content_path>` or an object storage location such as `s3://tts/`. The bot adds a trailing `/` when it is missing.

## TTS audio files

Hex audio uses `hex_<char>.wav` for `0`-`9` and uppercase `A`-`F`, in the `hex/` folder.

Morse audio uses `morse_dot.wav` and `morse_dash.wav`, in the `morse/` folder, and plays A-Z, 0-9, and spaces.

A custom encoding names its own audio files, relative to its folder. The folder is named after the encoding unless the encoding sets a `folder`.

The bot skips a missing file and logs a warning.

## DJ config options

- `tts_config` in a playlist sets the default `encoding` by name (`hex`, `morse`, or a custom encoding).
- A playlist entry can set its own `encoding`.
- `channel_status_hint` (default `true`) turns the generated channel status hint on or off. Set it in `tts_config` or in a playlist entry. The entry wins. When off, the `channel_status` of the defaults applies.

## Web portal

Open `http://localhost:3000` (or your `WEB_PORT`) while the bot runs.

The portal shows:
- Live status of each active guild
- Audio tracks with volume indicators
- TTS playback with loop counters
- DJ state

The portal can:
- Join and leave a voice channel from a guild's page.
- Save signal presets, playlists, and DJ configs under a new name (Save as). The built-in default presets are read-only and tagged "Default".
- Create and edit TTS encodings: the audio file for each character in the character set, the code for each message character, case sensitivity, the symbols used to mask the channel status hint, and the pauses. The editor warns about missing audio files. The built-in morse encoding is read-only.
- Delete a file from object storage in the file browser. The bot refuses when a playlist, DJ config, or TTS encoding uses the file.

A guild is active when its DJ runs. Joining voice activates a guild and does not restart a running DJ. Without voice, the DJ skips channel status and announcements. Leaving voice keeps the guild active.

## Metrics

The bot serves Prometheus metrics at `/metrics` on the web port (`WEB_PORT`), so a scraper can pull them. The endpoint has no authentication. To also push metrics to Grafana Cloud every 30 seconds, set `GRAFANA_METRICS_URL` (the OTLP metrics endpoint for your region, ending in `/otlp/v1/metrics`) and `GRAFANA_API_KEY`. Without them the bot does not push metrics.

## Commands

### DJ commands

- `/dj join` - Join a voice channel to broadcast audio.
- `/dj skip` - Move the DJ to its next state now. Optionally pick a segment from a named playlist. In a playlist with `playback: all`, skipping without a playlist plays that playlist's next entry. Naming a playlist starts that playlist over.
- `/dj idle` - Make the DJ go idle now. Optionally play a signal preset, for a number of seconds or until the DJ is advanced.
- `/dj track` - Play an audio track now.
- `/dj tts` - Play a text message as TTS now. Optionally set the encoding by name and the segment defaults of a named playlist.
- `/dj status` - Show the DJ's current status.
- `/dj configure` - Switch the DJ to another DJ config.
- `/dj announcements add` - Add a text channel to the announcement channels. The DJ posts each announcement to every channel in the list.
- `/dj announcements remove` - Remove a channel from the list. An empty list turns announcements off.
- `/dj signal_preset` - Set or clear the DJ's signal preset.
  - `fade_duration` sets the fade in and out in seconds (`0` switches instantly).
  - `duration` sets how long it lasts in seconds.
  - By default this sets the background preset, and clearing returns to rotation.
  - `override: true` sets the override, which beats every other preset (default fade 2 seconds).
- `/dj channel_status` - Set or clear the DJ's channel status.
  - `duration` sets how long it lasts in seconds.
  - By default this sets the background status, and clearing returns to rotation.
  - `override: true` sets the override, which beats every other status.
  - With `override: true`, `unmanaged: true` leaves the status untouched.

### Admin commands

These require the Administrator permission.

- `/speak` - Send a message with an optional embed to the current channel.
- `/activity` - Set the bot's custom status.

## License

This project is provided as-is.
