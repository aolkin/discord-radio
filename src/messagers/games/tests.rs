use super::definition::GameDefinition;
use super::running_game::RunningGame;
use super::value::{StoredValues, Type, Value};
use crate::audio::dj::config::registry::DJConfigRegistry;
use crate::audio::dj::tts::TtsEncodings;
use crate::bot_command::{BotCommand, DjBotCommand, GameState, TurnGameRequest};
use crate::bucket::FileResolver;
use crate::bucket::registry::JsonRegistry;
use crate::messagers::{
    Action, Countdown, IncomingMessage, Mention, Messager, MessagerBinding, MessagerCommand,
    RepliedTo, Response,
};
use crate::persistence::{FileStore, StateStore as _};
use crate::state::{BotState, Data};
use chrono::{TimeDelta, Utc};
use futures_util::future::join_all;
use serde_json::{Value as Json, json};
use serenity::model::id::{ChannelId, GuildId, MessageId, UserId};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use strum::VariantNames as _;

fn message(content: &str) -> IncomingMessage {
    IncomingMessage {
        message_id: MessageId::new(1),
        author_id: UserId::new(2),
        author_roles: Vec::new(),
        raw_content: content.to_string(),
        content: content.to_string(),
        mentions: Vec::new(),
        replied_to: RepliedTo::None,
    }
}

fn lock() -> Json {
    json!({
        "name": "lock",
        "settings": [
            {"name": "answer", "type": "text", "default": "swordfish"},
            {"name": "limit", "type": "duration", "default": 2},
        ],
        "vars": [{"name": "misses", "type": "number"}],
        "triggers": [
            {"on": "activated", "rules": [{"actions": [{"type": "send", "text": "Say the word"}]}]},
            {"on": "message", "rules": [
                {
                    "conditions": [
                        {"left": {"message": "text"}, "op": "equals", "right": {"setting": "answer"}},
                    ],
                    "actions": [{"type": "deactivate"}, {"type": "send", "text": "Right after {misses}"}],
                },
                {"actions": [
                    {"type": "increase", "var": "misses", "by": {"value": 1}},
                    {"type": "send", "text": "{misses} of {limit}"},
                ]},
            ]},
        ],
    })
}

fn load(handler: &Json) -> Box<dyn Messager> {
    serde_json::from_value(handler.clone()).unwrap()
}

fn place(game: Json, settings: Json) -> anyhow::Result<Box<dyn Messager>> {
    let game: GameDefinition = serde_json::from_value(game)?;
    game.check()?;
    let settings = serde_json::from_value(settings)?;
    Ok(Box::new(RunningGame::new(game, &settings)?))
}

fn bound(game: Json, settings: Json) -> MessagerBinding {
    MessagerBinding::new(
        GuildId::new(1),
        ChannelId::new(2),
        "test".to_string(),
        place(game, settings).unwrap(),
    )
}

fn game_with(vars: Json, on: &str, rule: Json) -> Json {
    json!({"name": "test", "vars": vars, "triggers": [{"on": on, "rules": [rule]}]})
}

fn described(responses: Vec<Response>) -> Vec<String> {
    responses
        .into_iter()
        .map(|response| described_action(&response.action))
        .collect()
}

fn described_action(action: &Action) -> String {
    match action {
        Action::Message(message) => format!("send {}", message.contents.content),
        Action::Activate(active) => format!("active {active}"),
        action => panic!("unexpected {action:?}"),
    }
}

#[test]
fn a_game_plays_through_and_survives_a_restart() {
    let mut game = place(lock(), json!({"answer": "tuna"})).unwrap();
    assert_eq!(described(game.activated(true)), ["send Say the word"]);
    assert_eq!(described(game.handle(&message("cod"))), ["send 1 of 2"]);
    let mut game = load(&serde_json::to_value(&game).unwrap());
    assert_eq!(
        described(game.handle(&message(" Tuna "))),
        ["active false", "send Right after 1"]
    );
}

#[test]
fn a_failed_action_undoes_its_rule() {
    let rule = json!({"actions": [
        {"type": "set", "var": "said", "value": {"message": "text"}},
        {"type": "send", "text": "hello"},
        {"type": "increase", "var": "total", "by": {"value": 1e308}},
    ]});
    let vars = json!([
        {"name": "said", "type": "text"},
        {"name": "total", "type": "number", "initial": 1e308},
    ]);
    let mut game = place(game_with(vars, "message", rule), json!({})).unwrap();
    assert_eq!(described(game.handle(&message("hi"))), [""; 0]);
    assert_eq!(state(&*game)["vars"], json!({"said": "", "total": 1e308}));
}

fn state(game: &dyn Messager) -> Json {
    serde_json::to_value(game).unwrap()
}

fn run(binding: &mut MessagerBinding, mut ready: VecDeque<(MessageId, Action)>) -> Vec<String> {
    let mut seen = Vec::new();
    while let Some((target, action)) = ready.pop_front() {
        match action {
            Action::Activate(active) => ready.extend(binding.activate(active)),
            Action::StartTimer { timer, length } => binding.start_timer(timer, length),
            Action::CancelTimer(timer) => binding.cancel_timer(&timer),
            Action::TimerFinished(timer) => ready.extend(binding.finish_timer(target, &timer)),
            action => seen.push(described_action(&action)),
        }
    }
    seen
}

fn turn(binding: &mut MessagerBinding, active: bool) -> Vec<String> {
    let ready = binding.activate(active);
    run(binding, ready)
}

fn say(binding: &mut MessagerBinding, text: &str) -> Vec<String> {
    let responses = binding.handler.handle(&message(text));
    let ready = binding.extract_ready(MessageId::new(9), responses);
    run(binding, ready)
}

fn pass(binding: &mut MessagerBinding, seconds: u64) -> Vec<String> {
    for pending in &mut binding.pending {
        pending.deadline -= Duration::from_secs(seconds);
    }
    let mut seen = Vec::new();
    loop {
        let ready = binding.get_ready_actions();
        if ready.is_empty() {
            return seen;
        }
        seen.extend(run(binding, ready));
    }
}

#[test]
fn timers_restart_cancel_and_are_dropped_while_the_game_is_off() {
    let start = |timer: &str, seconds: f64| json!({"type": "start_timer", "timer": timer, "seconds": {"value": seconds}});
    let on = |text: &str, actions: Json| {
        json!({
            "conditions": [{"left": {"message": "text"}, "op": "equals", "right": {"value": text}}],
            "actions": actions,
        })
    };
    let game = json!({
        "name": "test",
        "triggers": [
            {"on": "message", "rules": [
                on("start", json!([start("a", 10.0), start("b", 10.0)])),
                on("cancel", json!([{"type": "cancel_timer", "timer": "a"}])),
                on("loop", json!([start("loop", 0.0)])),
            ]},
            {"on": "deactivated", "rules": [{"actions": [start("b", 0.0), {"type": "send", "text": "bye"}]}]},
            {"on": "timer", "timer": "a", "rules": [{"actions": [
                {"type": "send", "text": "a"},
                {"type": "cancel_timer", "timer": "b"},
            ]}]},
            {"on": "timer", "timer": "b", "rules": [{"actions": [{"type": "send", "text": "b"}]}]},
            {"on": "timer", "timer": "loop", "rules": [{"actions": [
                {"type": "send", "text": "again"},
                start("loop", -5.0),
            ]}]},
        ],
    });
    let mut game = bound(game, json!({}));
    turn(&mut game, true);

    say(&mut game, "start");
    pass(&mut game, 6);
    say(&mut game, "start");
    assert_eq!(pass(&mut game, 6), [""; 0]);
    assert_eq!(pass(&mut game, 4), ["send a"]);
    assert!(game.pending.is_empty());

    say(&mut game, "start");
    say(&mut game, "cancel");
    assert_eq!(pass(&mut game, 10), ["send b"]);

    say(&mut game, "loop");
    assert_eq!(pass(&mut game, 0), [""; 0]);
    assert_eq!(pass(&mut game, 1), ["send again"]);
    assert_eq!(pass(&mut game, 1000), ["send again"]);

    say(&mut game, "start");
    assert_eq!(turn(&mut game, false), ["send bye"]);
    assert_eq!(pass(&mut game, 1), [""; 0]);
    turn(&mut game, true);
    assert_eq!(pass(&mut game, 9), ["send a"]);
    assert!(game.pending.is_empty());
}

async fn bot_state(dir: &tempfile::TempDir) -> Data {
    let files = FileResolver::new(dir.path().to_string_lossy().to_string(), None);
    let path = |kind: &str| format!("{kind}/");
    let configs = DJConfigRegistry::from_storage(
        path("configs"),
        path("playlists"),
        path("schedules"),
        files.clone(),
    );
    let encodings = JsonRegistry::from_storage(path("encodings"), files.clone()).await;
    Box::leak(Box::new(BotState::new(
        files.clone(),
        TtsEncodings::new(encodings, String::new()),
        Arc::new(FileStore::new(dir.path().to_path_buf())),
        JsonRegistry::from_storage(path("presets"), files.clone()).await,
        JsonRegistry::from_storage(path("games"), files).await,
        configs.await,
        UserId::new(1),
        songbird::Songbird::serenity(),
    )))
}

#[tokio::test]
async fn commands_turn_only_the_games_of_their_server_on_and_off() {
    let dir = tempfile::tempdir().unwrap();
    let data = bot_state(&dir).await;
    let (guild, room) = (GuildId::new(1), ChannelId::new(2));
    let count =
        |var: &str| json!({"actions": [{"type": "increase", "var": var, "by": {"value": 1}}]});
    let counter = json!({
        "name": "counter",
        "vars": [{"name": "ons", "type": "number"}, {"name": "offs", "type": "number"}],
        "triggers": [
            {"on": "activated", "rules": [count("ons")]},
            {"on": "deactivated", "rules": [count("offs")]},
        ],
    });
    let mut switcher = game_with(
        json!([]),
        "message",
        json!({"actions": [{"type": "command", "command": "turn_game", "fields": {
            "channel_id": {"setting": "room"},
            "title": {"value": "counter"},
            "state": {"value": "off"},
        }}]}),
    );
    switcher["settings"] = json!([{"name": "room", "type": "channel"}]);
    let add = |title: &str, game: Json, settings: Json, active: bool| {
        let handler = place(game, settings).unwrap();
        data.add_messager(guild, room, title.to_string(), handler, active)
            .unwrap()
            .unwrap();
    };
    add("counter", counter, json!({}), false);
    add("switcher", switcher, json!({"room": "2"}), true);
    let mut status = data.messagers.lock().unwrap()[&room]["counter"]
        .status
        .clone();
    let turn = |guild_id: u64, title: &str, state: GameState| {
        let command = BotCommand::TurnGame(TurnGameRequest {
            channel_id: room,
            title: title.to_string(),
            state,
        });
        async move { command.run(data, GuildId::new(guild_id)).await }
    };

    turn(1, "counter", GameState::On).await.unwrap();
    turn(1, "counter", GameState::On).await.unwrap();
    for (guild_id, title) in [(9, "counter"), (1, "Counter")] {
        assert_eq!(
            problem(turn(guild_id, title, GameState::Off).await),
            format!("this server has no game named {title:?} in channel 2")
        );
    }
    let wait = Duration::from_secs(5);
    let on = tokio::time::timeout(wait, status.wait_for(|status| status.active));
    assert_eq!(on.await.unwrap().unwrap().state["vars"]["offs"], 0.0);
    data.send_to_messagers(room, MessagerCommand::Message(message("go")))
        .unwrap();
    let off = tokio::time::timeout(wait, status.wait_for(|status| !status.active));
    assert_eq!(
        off.await.unwrap().unwrap().state["vars"],
        json!({"ons": 1.0, "offs": 1.0})
    );
}

#[test]
fn a_game_that_turns_itself_back_on_waits_first() {
    let turn_on = json!({"type": "command", "command": "turn_game", "fields": {
        "channel_id": {"setting": "room"}, "title": {"value": "test"}, "state": {"value": "on"},
    }});
    let game = json!({
        "name": "test",
        "settings": [{"name": "room", "type": "channel"}],
        "triggers": [
            {"on": "message", "rules": [{"actions": [turn_on]}]},
            {"on": "activated", "rules": [{"actions": [{"type": "deactivate"}]}]},
            {"on": "deactivated", "rules": [{"actions": [turn_on]}]},
        ],
    });
    let mut game = bound(game, json!({"room": "2"}));
    let command = ["turn on game \"test\" in channel 2"];
    assert_eq!(say(&mut game, "go"), command);
    assert_eq!(turn(&mut game, true), [""; 0]);
    assert_eq!(pass(&mut game, 1), command);
}

#[tokio::test]
async fn a_schedule_catches_up_after_the_games_are_restored() {
    let dir = tempfile::tempdir().unwrap();
    let now = Utc::now();
    let due = (now - TimeDelta::seconds(30)).format("%Y%m%dT%H%M%SZ");
    let schedule = json!({"name": "late", "triggers": [{
        "rrule": format!("DTSTART:{due}\nRRULE:FREQ=DAILY"),
        "command": {"turn_game": {"channel_id": "2", "title": "test", "state": "on"}},
    }]});
    std::fs::create_dir(dir.path().join("schedules")).unwrap();
    std::fs::write(dir.path().join("schedules/late.json"), schedule.to_string()).unwrap();
    let data = bot_state(&dir).await;
    let game = bound(json!({"name": "test"}), json!({}));
    let store = &data.state_store;
    store.save_messager(&game).await.unwrap();
    store
        .save_guild_schedule(game.guild_id, "late")
        .await
        .unwrap();
    store
        .save_schedule_run_through(now - TimeDelta::minutes(1))
        .await
        .unwrap();

    tokio::spawn(crate::schedule::runner::run(data));
    tokio::time::sleep(Duration::from_millis(100)).await;
    crate::startup::restore_messagers(data).await.unwrap();
    data.restored.set(()).unwrap();
    let mut status = data.messagers.lock().unwrap()[&game.channel_id]["test"]
        .status
        .clone();
    let on = status.wait_for(|status| status.active);
    let on = tokio::time::timeout(Duration::from_secs(5), on).await;
    assert!(on.is_ok());
}

#[test]
fn every_bot_command_has_its_fields() {
    let names: Vec<_> = DjBotCommand::VARIANTS
        .iter()
        .chain(BotCommand::VARIANTS.iter().filter(|name| **name != "dj"))
        .copied()
        .collect();
    let table: serde_json::Map<_, _> = names
        .iter()
        .map(|name| {
            let fields = command_fields(name).unwrap_or_else(|| panic!("{name} has no fields"));
            (name.to_string(), serde_json::to_value(fields).unwrap())
        })
        .collect();
    let portal: Json =
        serde_json::from_str(include_str!("../../../portal/src/game-commands.json")).unwrap();
    assert_eq!(Json::from(table), portal, "the portal's table differs");

    let settings = json!([
        {"name": "room", "type": "channel"},
        {"name": "prize", "type": "playlist", "default": "victory"},
        {"name": "motto", "type": "text", "default": "{prize}"},
    ]);
    let run = |name: &str, fields: &Json| {
        let mut game = game_with(
            json!([]),
            "activated",
            json!({"actions": [{"type": "command", "command": name, "fields": fields}]}),
        );
        game["settings"] = settings.clone();
        let mut responses = place(game, json!({"room": "7"}))?.activated(true);
        anyhow::ensure!(responses.len() == 1, "the rule failed");
        let Action::Command(command) = responses.remove(0).action else {
            panic!("{name} is not a command");
        };
        assert_eq!(command.name(), name);
        let json = serde_json::to_value(&command)?;
        Ok(json.get("dj").or(json.get(name)).unwrap().clone())
    };
    for name in names {
        let all = command_fields(name).unwrap();
        let slot = |ty: &Type| match ty {
            Type::Channel => json!({"setting": "room"}),
            Type::Playlist => json!({"setting": "prize"}),
            Type::Choice(options) => json!({"value": options[0]}),
            ty if ty.is_number() => json!({"value": 2}),
            _ => json!({"value": "words"}),
        };
        let fields = |only_required: bool| -> Json {
            all.iter()
                .filter(|field| field.required || !only_required)
                .map(|field| (field.name.to_string(), slot(&field.ty)))
                .collect::<serde_json::Map<_, _>>()
                .into()
        };
        let command = run(name, &fields(false)).unwrap();
        let empty: Vec<_> = command
            .as_object()
            .unwrap()
            .iter()
            .filter(|(_, value)| value.is_null())
            .collect();
        assert!(empty.is_empty(), "{name} leaves out {empty:?}");
        for field in &all {
            let is_there = command.get(field.name).is_some() || field.required_with.is_some();
            assert!(is_there, "{name} does not take {}", field.name);
        }
        run(name, &fields(true)).unwrap();
    }

    let manual = || json!({"value": "manual"});
    for (name, fields, expected) in [
        (
            "advance",
            json!({}),
            Ok(json!({"type": "advance", "playlist": null})),
        ),
        (
            "advance",
            json!({"playlist": {"value": null}}),
            Ok(json!({"type": "advance", "playlist": null})),
        ),
        ("voice_channel", json!({}), Ok(json!({"channel_id": null}))),
        (
            "set_channel_status",
            json!({"tier": manual(), "status": {"value": "fixed"}, "text": {"value": "on {prize}"}}),
            Ok(
                json!({"type": "set_channel_status", "tier": "manual", "status": {"fixed": "on victory"}, "duration": null}),
            ),
        ),
        (
            "set_channel_status",
            json!({"tier": manual(), "status": {"value": "unmanaged"}, "text": {"value": "on air"}}),
            Ok(
                json!({"type": "set_channel_status", "tier": "manual", "status": "unmanaged", "duration": null}),
            ),
        ),
        (
            "set_channel_status",
            json!({"tier": manual(), "status": {"value": "fixed"}}),
            Err("the field 'text' is empty"),
        ),
        (
            "send_message",
            json!({"channel_id": {"setting": "room"}, "content": {"setting": "motto"}}),
            Ok(json!({"channel_id": "7", "content": "{prize}"})),
        ),
        (
            "send_message",
            json!({"channel_id": {"setting": "room"}, "content": {"value": "{gone}"}}),
            Err("field 'content': there is no game value 'gone'"),
        ),
        (
            "tts_message",
            json!({"message": {"value": "{message text}"}}),
            Err("field 'message': 'message text' needs a player's message"),
        ),
        ("dance", json!({}), Err("there is no such command")),
        (
            "advance",
            json!({"volume": {"value": 1}}),
            Err("there is no field 'volume'"),
        ),
        ("set_config", json!({}), Err("the field 'config' is empty")),
        (
            "play_track",
            json!({"filename": {"value": " "}}),
            Err("the field 'filename' is empty"),
        ),
        (
            "voice_channel",
            json!({"channel_id": {"value": "7"}}),
            Err("field 'channel_id': a channel cannot be typed in"),
        ),
        (
            "send_message",
            json!({"channel_id": {"setting": "prize"}}),
            Err("field 'channel_id': 'prize' is a playlist, not a channel"),
        ),
        (
            "set_signal_preset",
            json!({"tier": {"value": "forced"}}),
            Err("field 'tier': \"forced\" is not one of the options"),
        ),
        (
            "tts_message",
            json!({"message": {"value": "hi"}, "loops": {"value": 1.5}}),
            Err("field 'loops': the number is not whole"),
        ),
        (
            "tts_message",
            json!({"message": {"value": "hi"}, "volume": {"value": -1}}),
            Err("field 'volume': the number is negative"),
        ),
        (
            "force_idle",
            json!({"duration": {"value": 1e19}}),
            Err("field 'duration': the duration is more than 365 days"),
        ),
    ] {
        let expected =
            expected.map_err(|e| format!("turned on, rule 1: bot command '{name}': {e}"));
        assert_eq!(run(name, &fields).map_err(|e| format!("{e:#}")), expected);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn games_that_save_at_once_all_keep_their_timers() {
    let dir = tempfile::tempdir().unwrap();
    let store = FileStore::new(dir.path().to_path_buf());
    let mut games: Vec<_> = (0..8)
        .map(|index| {
            let mut game = bound(json!({"name": "test"}), json!({}));
            game.name = index.to_string();
            game
        })
        .collect();
    for game in &games {
        store.save_messager(game).await.unwrap();
    }
    for game in &mut games {
        game.start_timer("a".to_string(), Duration::from_secs(60));
    }
    let (removed, kept) = games.split_first().unwrap();
    let saves = join_all(kept.iter().map(|game| store.save_messager(game)));
    let (saves, remove) = tokio::join!(
        saves,
        store.remove_messager(removed.channel_id, &removed.name)
    );
    remove.unwrap();
    saves.into_iter().for_each(Result::unwrap);

    let saved = store.load_messagers().await.unwrap();
    assert_eq!(saved.len(), kept.len());
    assert!(saved.iter().all(|game| game.pending.len() == 1));
}
