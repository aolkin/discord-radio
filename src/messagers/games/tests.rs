mod scripts;

use super::definition::GameDefinition;
use super::running_game::RunningGame;
use crate::bot_command::{BotCommand, GameState, TurnGameRequest};
use crate::bucket::FileResolver;
use crate::messagers::{
    Action, Countdown, IncomingMessage, Mention, Messager, MessagerBinding, MessagerCommand,
    MessagerStatus, RepliedTo, Response,
};
use crate::persistence::{FileStore, StateStore as _};
use crate::state::{BotState, Data};
use futures_util::future::join_all;
use serde_json::{Value as Json, json};
use serenity::model::id::{ChannelId, GuildId, MessageId, UserId};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use strum::VariantNames as _;
use tokio::sync::oneshot;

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

#[test]
fn an_edited_game_keeps_what_its_running_games_still_declare() {
    let say = |text: &str| json!({"rules": [{"actions": [{"type": "send", "text": text}]}]});
    let trigger = |on: Json, rules: Json| {
        let mut trigger = rules;
        trigger
            .as_object_mut()
            .unwrap()
            .extend(on.as_object().unwrap().clone());
        trigger
    };
    let loud = [
        trigger(json!({"on": "activated"}), say("on")),
        trigger(json!({"on": "settings_changed"}), say("{changed setting}")),
        trigger(
            json!({"on": "timer", "timer": "kept"}),
            say("time's up, {word}"),
        ),
    ];
    let mut old = json!({
        "name": "test",
        "settings": [
            {"name": "word", "type": "text", "default": "tuna"},
            {"name": "retyped", "type": "text"},
            {"name": "gone", "type": "number"},
            {"name": "more options", "type": {"choice": ["a", "b"]}},
            {"name": "fewer options", "type": {"choice": ["a", "b"]}},
        ],
        "vars": [
            {"name": "misses", "type": "number"},
            {"name": "retyped var", "type": "number"},
            {"name": "gone var", "type": "text"},
        ],
        "named": [{"name": "double", "formula": formula("plus", &[json!({"var": "misses"}), json!({"var": "misses"})])}],
        "triggers": loud,
    });
    let start =
        |timer: &str| json!({"type": "start_timer", "timer": timer, "seconds": {"value": 10}});
    let later = json!({"type": "send", "text": "later, {double}", "delay": {"value": 20}});
    old["triggers"].as_array_mut().unwrap().extend([
        trigger(json!({"on": "timer", "timer": "dropped"}), say("dropped")),
        json!({"on": "message", "rules": [{"actions": [
            {"type": "increase", "var": "misses", "by": {"value": 1}},
            {"type": "increase", "var": "retyped var", "by": {"value": 1}},
            start("kept"), start("dropped"), later,
        ]}]}),
    ]);
    let new = json!({
        "name": "test",
        "settings": [
            {"name": "word", "type": "text", "default": "cod"},
            {"name": "retyped", "type": "number", "default": 4},
            {"name": "more options", "type": {"choice": ["c", "b", "a"]}},
            {"name": "fewer options", "type": {"choice": ["c", "a"]}},
            {"name": "added", "type": "duration", "default": 9},
            {"name": "room", "type": "channel"},
        ],
        "vars": [
            {"name": "misses", "type": "number", "initial": 100},
            {"name": "retyped var", "type": {"list": "text"}, "initial": ["x"]},
            {"name": "added var", "type": "text", "initial": "hi"},
        ],
        "triggers": loud,
    });

    let settings = json!({"word": "eel", "retyped": "z", "gone": 3, "more options": "b", "fewer options": "b"});
    let mut binding = bound(old, settings);
    assert_eq!(turn(&mut binding, true), ["send on"]);
    self::say(&mut binding, "guess");
    let new: Arc<GameDefinition> = Arc::new(serde_json::from_value(new).unwrap());
    new.check().unwrap();
    binding.update_game(Arc::clone(&new)).unwrap();
    binding.update_game(new).unwrap();
    let waiting = binding.pending.iter().map(|pending| pending.action.kind());
    assert_eq!(waiting.collect::<Vec<_>>(), ["message", "timer_finished"]);
    let mut binding = restarted(&binding);

    let state = state(binding.handler.as_ref());
    assert_eq!(
        state["settings"],
        json!({"word": "eel", "retyped": 4.0, "more options": "b", "fewer options": "c", "added": 9.0, "room": null})
    );
    assert_eq!(
        state["vars"],
        json!({"misses": 1.0, "retyped var": ["x"], "added var": "hi"})
    );
    assert!(binding.active && binding.name == "test");
    assert_eq!(pass(&mut binding, 10), ["send time's up, eel"]);
    assert_eq!(pass(&mut binding, 10), ["send later, 2"]);
    assert!(binding.pending.is_empty());
    let ready = binding
        .configure(json!({"word": "eel", "room": "5"}))
        .unwrap();
    assert_eq!(run(&mut binding, ready), ["send more options", "send room"]);
}

#[tokio::test]
async fn a_saved_game_reaches_its_running_games_without_losing_a_guess() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("games")).unwrap();
    let counter = |name: &str, var: &str| {
        let count = |var: &str| json!({"type": "increase", "var": var, "by": {"value": 1}});
        json!({
            "name": name,
            "vars": [{"name": "guesses", "type": "number"}, {"name": var, "type": "number"}],
            "triggers": [{"on": "message", "rules": [{"actions": [count("guesses"), count(var)]}]}],
        })
    };
    let save = |game: Json| {
        let file = format!("games/{}.json", game["name"].as_str().unwrap());
        std::fs::write(dir.path().join(file), game.to_string()).unwrap();
    };
    save(counter("saved", "before"));
    let data = bot_state(&dir).await;
    let room = ChannelId::new(2);
    let games = [
        ("one", "saved", "before", "after"),
        ("two", "saved", "before", "after"),
        ("alone", "not saved", "placed", "placed"),
    ];
    for (title, name, before, _) in games {
        let handler = place(counter(name, "placed"), json!({})).unwrap();
        data.add_messager(GuildId::new(1), room, title.to_string(), handler, true)
            .unwrap()
            .unwrap();
        let (_, state) = data.messager_state(room, title).unwrap();
        assert_eq!(state["vars"], json!({"guesses": 0.0, before: 0.0}));
    }
    let guess = || {
        data.send_to_messagers(room, message("go")).unwrap();
    };
    let reaches = async |title: &str, guesses: f64, var: &str| {
        let mut status = data.messagers.lock().unwrap()[&room][title].status.clone();
        let reached = status.wait_for(|MessagerStatus { state, .. }| {
            state["vars"]["guesses"] == guesses && state["vars"].get(var).is_some()
        });
        let reached = tokio::time::timeout(Duration::from_secs(5), reached).await;
        reached.unwrap().unwrap().state["vars"][var].as_f64()
    };

    save(counter("saved", "after"));
    tokio::join!(data.games.reload(), async {
        for _ in 0..20 {
            guess();
            tokio::task::yield_now().await;
        }
    });
    for (title, _, _, after) in games {
        reaches(title, 20.0, after).await;
    }
    guess();
    for (title, _, _, after) in games {
        assert!(reaches(title, 21.0, after).await > Some(0.0));
    }

    let (reply, result) = oneshot::channel();
    let command = MessagerCommand::Configure(json!({"gone": 1}), reply);
    data.update_messager(room, "one", vec![command])
        .unwrap()
        .unwrap();
    let result = tokio::time::timeout(Duration::from_secs(5), result).await;
    assert_eq!(
        problem(result.unwrap().unwrap()),
        "there is no setting 'gone'"
    );
}

#[test]
fn an_edit_runs_the_rules_once_per_changed_setting() {
    let game = json!({
        "name": "test",
        "settings": [
            {"name": "word", "type": "text", "default": "tuna"},
            {"name": "limit", "type": "number", "default": 5},
            {"name": "hints", "type": {"list": "text"}, "default": ["a", "b"]},
        ],
        "vars": [{"name": "runs", "type": "number"}],
        "named": [
            {"name": "is word", "formula": formula("equals", &[json!({"message": "changed_setting"}), json!({"value": "word"})])},
        ],
        "triggers": [{"on": "settings_changed", "rules": [
            {
                "conditions": [{"left": {"named": "is word"}, "op": "is_yes"}],
                "actions": [
                    {"type": "increase", "var": "runs", "by": {"value": 1}},
                    {"type": "send", "text": "{runs}: word {word}, limit {limit}"},
                ],
            },
            {
                "conditions": [{"left": {"message": "changed_setting"}, "op": "equals", "right": {"value": "limit"}}],
                "actions": [
                    {"type": "increase", "var": "runs", "by": {"value": 1}},
                    {"type": "send", "text": "{runs}: {changed setting}"},
                ],
            },
        ]}],
    });
    let edit = |binding: &mut MessagerBinding, settings: Json| {
        let ready = binding.configure(settings).unwrap();
        run(binding, ready)
    };
    let mut binding = restarted(&bound(game, json!({})));
    assert_eq!(edit(&mut binding, json!({"limit": 5})), [""; 0]);
    assert_eq!(
        edit(&mut binding, json!({"limit": 6, "word": "Tuna"})),
        ["send 1: word Tuna, limit 6", "send 2: limit"]
    );
    assert_eq!(
        edit(
            &mut binding,
            json!({"limit": 6.0, "word": "Tuna", "hints": ["b", "a"]})
        ),
        [""; 0]
    );
    turn(&mut binding, true);
    assert_eq!(
        edit(&mut binding, json!({"limit": 6})),
        ["send 3: word tuna, limit 6"]
    );
    assert!(binding.configure(json!({"limit": "x"})).is_err());
    assert_eq!(state(binding.handler.as_ref())["vars"]["runs"], 3.0);
}

#[test]
fn the_changed_setting_is_read_only_when_settings_change() {
    let detail = json!({"message": "changed_setting"});
    let equals = |right: &str| json!({"conditions": [{"left": detail, "op": "equals", "right": {"value": right}}]});
    let equalled = |left: &str| json!({"conditions": [{"left": {"value": left}, "op": "equals", "right": detail}]});
    let equal = |left: &str| {
        json!({"conditions": [
            {"left": formula("equals", &[json!({"value": left}), detail.clone()]), "op": "is_yes"},
        ]})
    };
    let send = |text: &str| json!({"actions": [{"type": "send", "text": text}]});
    let react = json!({"actions": [{"type": "react", "emoji": {"value": "✅"}}]});
    let reply = json!({"actions": [{"type": "send", "text": "hi", "reply": true}]});
    let place_rule = |on: &str, rule: &Json| {
        let mut trigger = json!({"on": on, "rules": [rule]});
        if on == "timer" {
            trigger["timer"] = json!("a");
        }
        let game = json!({
            "name": "test",
            "settings": [{"name": "word", "type": "text"}],
            "named": [
                {"name": "changed", "formula": formula("lower", std::slice::from_ref(&detail))},
                {"name": "said", "formula": formula("lower", &[json!({"message": "text"})])},
            ],
            "triggers": [trigger],
        });
        place(game, json!({}))
    };
    for rule in [
        equals("word"),
        equalled("word"),
        equal("word"),
        send("{changed setting} {changed}"),
    ] {
        place_rule("settings_changed", &rule).unwrap();
    }
    for (rule, expected) in [
        (equals("words"), "\"words\" is not one of the options"),
        (equalled("words"), "\"words\" is not one of the options"),
        (equal("words"), "\"words\" is not one of the options"),
        (react, "a reaction needs a player's message"),
        (reply, "a reply needs a player's message"),
        (
            send("{message author}"),
            "'message author' needs a player's message",
        ),
        (send("{said}"), "'said' needs a player's message"),
    ] {
        assert_eq!(
            problem(place_rule("settings_changed", &rule)),
            format!("settings change, rule 1: {expected}")
        );
    }
    for on in ["message", "activated", "deactivated", "timer"] {
        for (rule, name) in [
            (equals("word"), "changed setting"),
            (send("{changed setting}"), "changed setting"),
            (send("{changed}"), "changed"),
        ] {
            let problem = problem(place_rule(on, &rule));
            let expected = format!("rule 1: '{name}' needs a settings change");
            assert!(problem.ends_with(&expected), "{problem}");
        }
    }
}

async fn bot_state(dir: &tempfile::TempDir) -> Data {
    let folder = dir.path().to_path_buf();
    let files = FileResolver::new(folder.to_string_lossy().to_string(), None);
    let store = Arc::new(FileStore::new(folder));
    let songbird = songbird::Songbird::serenity();
    Box::leak(Box::new(
        BotState::new(files, store, UserId::new(1), songbird).await,
    ))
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
        assert!(turn(guild_id, title, GameState::Off).await.is_err());
    }
    let wait = Duration::from_secs(5);
    let on = tokio::time::timeout(wait, status.wait_for(|status| status.active));
    assert_eq!(on.await.unwrap().unwrap().state["vars"]["offs"], 0.0);
    data.send_to_messagers(room, message("go")).unwrap();
    let off = tokio::time::timeout(wait, status.wait_for(|status| !status.active));
    assert_eq!(
        off.await.unwrap().unwrap().state["vars"],
        json!({"ons": 1.0, "offs": 1.0})
    );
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
