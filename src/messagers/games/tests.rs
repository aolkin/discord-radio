use super::definition::GameDefinition;
use super::running_game::RunningGame;
use crate::messagers::{Action, IncomingMessage, Messager, MessagerBinding, RepliedTo, Response};
use crate::persistence::{FileStore, StateStore as _};
use futures_util::future::join_all;
use serde_json::{Value as Json, json};
use serenity::model::id::{ChannelId, GuildId, MessageId, UserId};
use std::collections::VecDeque;
use std::time::Duration;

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
