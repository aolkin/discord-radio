use crate::audio::dj::config::{DJConfig, Playlist};
use crate::messagers::games::GameDefinition;
use crate::schedule::Schedule;
use crate::web::routes::discord::{
    ChannelsResponse, EmojisResponse, GuildsResponse, RolesResponse,
};
use crate::web::routes::files::BrowseFilesResponse;
use crate::web::state_snapshot::BotSnapshot;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

fn contains(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Value::Object(actual), Value::Object(expected)) => expected
            .iter()
            .all(|(key, value)| actual.get(key).is_some_and(|a| contains(a, value))),
        (Value::Array(actual), Value::Array(expected)) => {
            actual.len() == expected.len()
                && actual.iter().zip(expected).all(|(a, e)| contains(a, e))
        }
        _ => actual == expected,
    }
}

fn check<T: DeserializeOwned + Serialize>(path: &str, json: &str) {
    let expected: Value =
        serde_json::from_str(json).unwrap_or_else(|e| panic!("{path} is not JSON: {e:#}"));
    let parsed: T = serde_json::from_value(expected.clone())
        .unwrap_or_else(|e| panic!("{path} does not match its type: {e:#}"));
    let actual: Value = serde_json::from_str(&serde_json::to_string(&parsed).unwrap()).unwrap();
    assert!(
        contains(&actual, &expected),
        "{path} changes when it is parsed and written back:\n{actual:#}"
    );
}

macro_rules! fixture {
    ($ty:ty, $path:literal) => {
        check::<$ty>(
            $path,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/portal/preview/fixtures/",
                $path
            )),
        )
    };
}

#[test]
fn preview_fixtures_round_trip() {
    fixture!(GuildsResponse, "guilds.json");
    fixture!(ChannelsResponse, "channels.json");
    fixture!(ChannelsResponse, "voice-channels.json");
    fixture!(RolesResponse, "roles.json");
    fixture!(EmojisResponse, "emojis.json");
    fixture!(BrowseFilesResponse, "files/tracks.json");
    fixture!(BrowseFilesResponse, "files/images.json");
    fixture!(BotSnapshot, "snapshots/playing-track.json");
    fixture!(BotSnapshot, "snapshots/playing-tts.json");
    fixture!(BotSnapshot, "snapshots/playing-noise.json");
    fixture!(Playlist, "playlists/track.json");
    fixture!(Playlist, "playlists/tts.json");
    fixture!(Playlist, "playlists/noise.json");
    fixture!(DJConfig, "dj-configs/default.json");
    fixture!(DJConfig, "dj-configs/quiet.json");
    fixture!(GameDefinition, "games/combination-lock.json");
    fixture!(GameDefinition, "games/escape-room.json");
    fixture!(GameDefinition, "games/letter-board.json");
    fixture!(GameDefinition, "games/passphrase-lock.json");
    fixture!(GameDefinition, "games/three-strikes.json");
    fixture!(GameDefinition, "games/word-hunt.json");
    fixture!(Schedule, "schedules/weekend.json");
    fixture!(Value, "bot-profile.json");
}
