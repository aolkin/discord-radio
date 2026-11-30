# Discord Radio

A Discord bot that broadcasts an automated radio station into a voice channel. It is built with Rust, Serenity, and Songbird.

## Features

- Shuffles uploaded audio files and avoids repeats.
- Reads messages aloud as TTS, as hexadecimal ASCII or as morse code.
- Adds static and signal processing to simulate a weak connection.
- Updates the voice channel status to match the playing segment.
- Posts announcements to text channels at the start of selected segments.
- Offers a web portal to monitor and configure the bot.

## Requirements

- Rust 1.100 or later
- `cmake`, `libopus-dev`, and `pkg-config`

On Ubuntu or Debian:

```bash
sudo apt update && sudo apt install -y cmake libopus-dev pkg-config
```

## Build and run

```bash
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
| `BOT_NAME` | `Discord Bot Portal` | Portal heading and tab title |
| `RUST_LOG` | `info` | Log filter |
| `HEX_AUDIO_FOLDER` | `audio/hex/` | Folder of hex audio files |
| `MORSE_AUDIO_FOLDER` | `audio/morse/` | Folder of morse audio files |

An audio folder can be a path under `<content_path>` or an object storage location such as `s3://hex/`. The bot adds a trailing `/` when it is missing.

## TTS audio files

Hex audio uses `hex_<char>.wav` for `0`-`9` and uppercase `A`-`F`.

Morse audio uses `morse_dot.wav` and `morse_dash.wav`. The files set the length of each dot and dash. The bot plays A-Z, 0-9, and spaces in any case, and skips other characters.

Morse silence:
- 100 ms after each dot or dash
- 300 ms after each letter
- 700 ms after each word and at the end of each loop

These lengths include the silence already after the last dot or dash. The channel status hint shows a random `·` or `−` for each letter.

The bot skips a missing file and logs a warning.

## DJ config options

- `playback` sets how a pool plays. Set it per pool.
  - `single` (default) plays one entry per pick.
  - `all` plays every entry once before the DJ picks another pool. With `order: weighted`, it plays entries by weight and skips those already played. With `order: sequential`, it plays them in file order and ignores weight.
- `tts_config` in a pool sets the default `encoding` (`hex` or `morse`). It can set `audio_folders.hex` or `audio_folders.morse` to use another folder.
- A pool entry can set its own `encoding` and an `audio_folder` for that encoding.
- `channel_status_hint` (default `true`) turns the generated channel status hint on or off. Set it in `tts_config` or in a pool entry. The entry wins. When off, the `channel_status` of the defaults applies.

## Web portal

Open `http://localhost:3000` (or your `WEB_PORT`) while the bot runs.

The portal shows:
- Live status of each active guild
- Audio tracks with volume indicators
- TTS playback with loop counters
- DJ state

The portal can:
- Join and leave a voice channel from a guild's page.
- Save signal presets, pools, and DJ configs under a new name (Save as). The built-in default presets are read-only and tagged "Default".
- Delete a file from object storage in the file browser. The bot refuses when a pool or DJ config uses the file.

A guild is active when its DJ runs. Joining voice activates a guild and does not restart a running DJ. Without voice, the DJ skips channel status and announcements. Leaving voice keeps the guild active.

## Commands

### DJ commands

- `/dj join` - Join a voice channel to broadcast audio.
- `/dj skip` - Move the DJ to its next state now. Optionally pick a segment from a named pool. In a pool with `playback: all`, skipping without a pool plays that pool's next entry. Naming a pool starts that pool over.
- `/dj idle` - Make the DJ go idle now. Optionally play a signal preset, for a number of seconds or until the DJ is advanced.
- `/dj track` - Play an audio track now.
- `/dj tts` - Play a text message as TTS now. Optionally set the encoding (`hex` or `morse`) and the segment defaults of a named pool.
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
