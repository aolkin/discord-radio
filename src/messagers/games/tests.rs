use super::definition::GameDefinition;
use super::running_game::RunningGame;
use super::value::{StoredValues, Type, Value};
use crate::bot_command::{BotCommand, DjBotCommand};
use crate::messagers::{
    Action, Countdown, IncomingMessage, Mention, Messager, MessagerBinding, RepliedTo, Response,
};
use crate::persistence::{FileStore, StateStore as _};
use futures_util::future::join_all;
use serde_json::{Value as Json, json};
use serenity::model::guild::Guild;
use serenity::model::id::{ChannelId, GuildId, MessageId, RoleId, UserId};
use std::collections::VecDeque;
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
        .map(|response| match response.action {
            Action::Message(message) => format!("send {}", message.contents.content),
            Action::Activate(active) => format!("active {active}"),
            action => panic!("unexpected {action:?}"),
        })
        .collect()
}

fn described_action(action: &Action) -> String {
    match action {
        Action::Message(message) if message.reply => format!("reply {}", message.contents.content),
        Action::Message(message) => format!("send {}", message.contents.content),
        Action::AddReaction(emoji) => format!("react {emoji}"),
        Action::RemoveReaction(emoji) => format!("unreact {emoji}"),
        Action::Countdown(Countdown { remaining, total }) => {
            format!("countdown {remaining} of {total}")
        }
        Action::ClockTick(part) => format!("tick {part}"),
        Action::Command(command) => command.to_string(),
        Action::Activate(active) => format!("active {active}"),
        Action::StartTimer { timer, length } => {
            format!("start {timer}, {}", length.as_secs_f64())
        }
        Action::CancelTimer(timer) => format!("cancel {timer}"),
        Action::TimerFinished(timer) => format!("finish {timer}"),
        Action::EditMessage(_) => panic!("unexpected {action:?}"),
    }
}

#[test]
fn example_games_pass_the_save_check() {
    let files = ["examples/games", "portal/preview/fixtures/games"]
        .into_iter()
        .flat_map(|folder| {
            std::fs::read_dir(format!("{}/{folder}", env!("CARGO_MANIFEST_DIR"))).unwrap()
        });
    let mut checked = 0;
    for file in files {
        let path = file.unwrap().path();
        let json = std::fs::read_to_string(&path).unwrap();
        let game: GameDefinition =
            serde_json::from_str(&json).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        game.check().unwrap_or_else(|e| panic!("{path:?}: {e:#}"));
        assert_eq!(path.file_stem().unwrap(), game.name.as_str());
        checked += 1;
    }
    assert!(checked > 0);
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
    assert_eq!(
        serde_json::to_value(&game).unwrap()["vars"],
        json!({"said": "", "total": 1e308})
    );
}

#[test]
fn a_failed_condition_counts_as_false_even_with_not() {
    let game = json!({
        "name": "test",
        "vars": [{"name": "solved", "type": "yes_no"}],
        "triggers": [{"on": "message", "rules": [
            {
                "conditions": [{"left": {"var": "solved"}, "op": "is_yes", "not": true}],
                "actions": [{"type": "send", "text": "first"}],
            },
            {"actions": [{"type": "send", "text": "second"}]},
        ]}],
    });
    let mut game: RunningGame =
        serde_json::from_value(json!({"game": game, "vars": {"solved": "broken"}})).unwrap();
    assert_eq!(described(game.handle(&message(""))), ["send second"]);
}

/// A rule with `count` "if" actions inside each other around the action.
fn nested_ifs(count: usize, action: Json) -> Json {
    let condition = json!({"left": {"value": true}, "op": "is_yes"});
    let nested = (0..count).fold(
        action,
        |action, _| json!({"type": "if", "condition": condition, "actions": [action]}),
    );
    json!({"actions": [nested]})
}

#[test]
fn placing_points_at_the_first_problem() {
    let vars = json!([{"name": "misses", "type": "number"}, {"name": "last", "type": "text"}]);
    let act = |action: Json| json!({"actions": [action]});
    let when = |condition: Json| json!({"conditions": [condition]});
    let rules = [
        (
            "message",
            act(json!({"type": "increase", "var": "last", "by": {"value": 1}})),
            "'last' is text, not a number",
        ),
        (
            "message",
            act(json!({"type": "increase", "var": "misses", "by": {"value": "1"}})),
            "\"1\" is text, not a number",
        ),
        (
            "message",
            act(json!({"type": "set", "var": "score", "value": {"value": 1}})),
            "there is no var 'score'",
        ),
        (
            "message",
            act(json!({"type": "set", "var": "last", "value": {"value": 1}})),
            "1 is a number, not text",
        ),
        (
            "message",
            act(json!({"type": "send", "text": "{score}"})),
            "there is no game value 'score'",
        ),
        (
            "message",
            act(json!({"type": "react", "emoji": {"value": "<:blob:1234>"}})),
            "'<:blob:1234>' is not a standard emoji",
        ),
        (
            "activated",
            act(json!({"type": "react", "emoji": {"value": "✅"}})),
            "a reaction needs a player's message",
        ),
        (
            "activated",
            act(json!({"type": "send", "text": "hi", "reply": true})),
            "a reply needs a player's message",
        ),
        (
            "deactivated",
            act(json!({"type": "send", "text": "{message text}"})),
            "'message text' needs a player's message",
        ),
        (
            "message",
            when(json!({"left": {"setting": "answer"}, "op": "is_empty"})),
            "there is no setting 'answer'",
        ),
        (
            "activated",
            when(json!({"left": {"message": "replies_to_bot"}, "op": "is_yes"})),
            "'replies to the bot' needs a player's message",
        ),
        (
            "activated",
            act(json!({"type": "send", "text": "hi {message author}"})),
            "'message author' needs a player's message",
        ),
        (
            "activated",
            act(json!({"type": "unreact", "emoji": {"value": "✅"}})),
            "a reaction needs a player's message",
        ),
        (
            "activated",
            act(json!({"type": "countdown", "remaining": {"value": 1}, "total": {"value": 1}})),
            "a countdown needs a player's message",
        ),
        (
            "message",
            act(json!({"type": "send", "text": " \n"})),
            "the message text is empty",
        ),
        (
            "message",
            act(json!({"type": "send", "text": "hi", "delay": {"var": "last"}})),
            "'last' is text, not a number",
        ),
        (
            "message",
            act(json!({"type": "react", "emoji": {"value": "✅"}, "delay": {"value": 1e300}})),
            "the wait is more than 365 days",
        ),
        (
            "message",
            act(json!({"type": "start_timer", "timer": "a", "seconds": {"value": 1e300}})),
            "the wait is more than 365 days",
        ),
        (
            "message",
            act(json!({"type": "start_timer", "timer": " ", "seconds": {"value": 1}})),
            "the timer's name is empty",
        ),
        (
            "message",
            act(json!({"type": "cancel_timer", "timer": ""})),
            "the timer's name is empty",
        ),
        (
            "message",
            nested_ifs(
                2,
                json!({"type": "set", "var": "last", "value": {"value": 1}}),
            ),
            "1 is a number, not text",
        ),
        (
            "message",
            nested_ifs(3, json!({"type": "deactivate"})),
            "an 'if' can hold one more 'if', no deeper",
        ),
        (
            "message",
            when(json!({"left": {"var": "last"}, "op": "equals", "right": {"var": "misses"}})),
            "'misses' is a number, not text",
        ),
        (
            "message",
            when(json!({"left": {"var": "last"}, "op": "more_than", "right": {"value": 1}})),
            "'is more than' does not fit text",
        ),
        (
            "message",
            when(json!({"left": {"var": "last"}, "op": "contains"})),
            "'contains' needs a value to compare with",
        ),
        (
            "message",
            when(json!({"left": {"var": "last"}, "op": "is_empty", "right": {"value": 1}})),
            "'is empty' takes no value to compare with",
        ),
    ];
    for (on, rule, expected) in rules {
        let place_name = match on {
            "message" => "player's message",
            "activated" => "turned on",
            _ => "turned off",
        };
        assert_eq!(
            problem(place(game_with(vars.clone(), on, rule), json!({}))),
            format!("{place_name}, rule 1: {expected}")
        );
    }

    let var = |name: &str| json!({"name": name, "type": "number"});
    for (game, expected) in [
        (json!({"vars": [var("")]}), "var '': the name is empty"),
        (
            json!({"vars": [var("a ")]}),
            "var 'a ': the name starts or ends with a space",
        ),
        (
            json!({"vars": [var("a}")]}),
            "var 'a}': the name contains a brace",
        ),
        (
            json!({"vars": [var("message text")]}),
            "var 'message text': the name is taken by a message detail",
        ),
        (
            json!({"settings": [var("a")], "vars": [var("a")]}),
            "var 'a': the name is used twice",
        ),
        (
            json!({"vars": [{"name": "a", "type": "yes_no", "initial": "yes"}]}),
            "var 'a': \"yes\" is text, not a yes/no value",
        ),
        (
            json!({"vars": [{"name": "a", "type": "number", "initial": null}]}),
            "var 'a': null is empty, not a number",
        ),
        (
            json!({"triggers": [{"on": "activated"}, {"on": "activated"}]}),
            "turned on: a game can have this trigger only once",
        ),
        (
            json!({"triggers": [
                {"on": "timer", "timer": "a"},
                {"on": "timer", "timer": "b"},
                {"on": "timer", "timer": " a "},
            ]}),
            "timer 'a' finishes: a game can have this trigger only once",
        ),
        (
            json!({"triggers": [{"on": "timer"}]}),
            "timer '' finishes: the timer's name is missing",
        ),
        (
            json!({"triggers": [{"on": "timer", "timer": " "}]}),
            "timer '' finishes: the timer's name is empty",
        ),
        (
            json!({"triggers": [{"on": "message", "timer": "a"}]}),
            "player's message: only a timer trigger names a timer",
        ),
        (
            json!({"triggers": [{"on": "timer", "timer": "a", "rules": [
                {"actions": [{"type": "send", "text": "{message text}"}]},
            ]}]}),
            "timer 'a' finishes, rule 1: 'message text' needs a player's message",
        ),
    ] {
        let mut game = game;
        game["name"] = json!("test");
        assert_eq!(problem(place(game, json!({}))), expected);
    }
}

#[test]
fn message_text_splits_at_braces() {
    use TextPart::{Literal, Name};
    for (text, parts) in [
        ("plain", vec![Literal("plain")]),
        ("a { b }c", vec![Literal("a "), Name("b"), Literal("c")]),
        ("} {open", vec![Literal("} {open")]),
    ] {
        assert_eq!(text_parts(text), parts);
    }
    for (number, shown) in [
        (2.0, "2"),
        (0.125, "0.125"),
        (0.1 + 0.2, "0.3"),
        (-0.0001, "0"),
        (f64::INFINITY, "inf"),
    ] {
        assert_eq!(Value::Number(number).to_string(), shown);
    }
}

#[test]
fn an_action_with_an_unknown_field_is_an_error() {
    for (action, expected) in [
        (
            json!({"type": "deactivate", "dealy": 5}),
            "unknown field `dealy`",
        ),
        (
            json!({"type": "send", "text": "hi", "dealy": 5}),
            "unknown field `dealy`",
        ),
        (
            json!({"type": "deactivate", "delay": {"value": 5}}),
            "unknown field `delay`",
        ),
    ] {
        let error = serde_json::from_value::<RuleAction>(action).unwrap_err();
        assert!(error.to_string().starts_with(expected), "{error}");
    }
}

fn state(game: &dyn Messager) -> Json {
    serde_json::to_value(game).unwrap()
}

#[test]
fn each_type_starts_and_shows_its_own_way() {
    let time = "2026-01-02T03:04:05Z";
    for (ty, blank, stored, shown) in [
        (json!("text"), json!(""), json!("hi"), "hi"),
        (json!("number"), json!(0.0), json!(2.5), "2.5"),
        (json!("yes_no"), json!(false), json!(true), "yes"),
        (
            json!({"choice": ["a, b", "c"]}),
            json!("a, b"),
            json!("c"),
            "c",
        ),
        (json!("time"), Json::Null, json!(time), "<t:1767323045:R>"),
        (json!("user"), Json::Null, json!("7"), "<@7>"),
        (json!("role"), Json::Null, json!("7"), "<@&7>"),
        (json!("channel"), Json::Null, json!("7"), "<#7>"),
        (json!("emoji"), Json::Null, json!("<:blob:7>"), "<:blob:7>"),
        (json!("playlist"), Json::Null, json!("victory"), "victory"),
        (
            json!({"list": "text"}),
            json!([]),
            json!(["a, b", "c"]),
            "a, b, c",
        ),
        (
            json!({"list": "role"}),
            json!([]),
            json!(["7", "8"]),
            "<@&7>, <@&8>",
        ),
    ] {
        let parsed: Type = serde_json::from_value(ty.clone()).unwrap();
        assert_eq!(serde_json::to_value(&parsed).unwrap(), ty);
        assert_eq!(parsed.to_json(&parsed.blank()).unwrap(), blank, "{ty}");
        let value = parsed.parse(&stored).unwrap();
        assert_eq!(parsed.to_json(&value).unwrap(), stored, "{ty}");
        assert_eq!(value.to_string(), shown, "{ty}");
    }
}

#[test]
fn declared_types_are_checked() {
    for (part, declared, expected) in [
        (
            "settings",
            json!({"type": "time"}),
            "a time can only be a var",
        ),
        (
            "settings",
            json!({"type": "user"}),
            "a user can only be a var",
        ),
        (
            "settings",
            json!({"type": {"list": "user"}}),
            "a user can only be a var",
        ),
        (
            "vars",
            json!({"type": {"choice": ["a"]}}),
            "a choice can only be a setting",
        ),
        (
            "vars",
            json!({"type": {"list": {"list": "text"}}}),
            "a list cannot hold lists",
        ),
        (
            "settings",
            json!({"type": {"choice": []}}),
            "a choice needs at least one option",
        ),
        (
            "settings",
            json!({"type": {"choice": ["a", " "]}}),
            "an option is empty",
        ),
        (
            "settings",
            json!({"type": {"choice": ["a", "A"]}}),
            "the option 'A' is there twice",
        ),
        (
            "settings",
            json!({"type": {"choice": ["a"]}, "default": "b"}),
            "\"b\" is not one of the options",
        ),
        (
            "settings",
            json!({"type": "role", "default": "7"}),
            "a role is filled in on placement, so it has no default",
        ),
        (
            "vars",
            json!({"type": {"list": "user"}, "initial": ["7"]}),
            "a user var starts empty, so it has no initial value",
        ),
        (
            "settings",
            json!({"type": {"list": "emoji"}, "default": ["✅", "<:blob:7>"]}),
            "'<:blob:7>' is not a standard emoji",
        ),
        (
            "settings",
            json!({"type": {"list": "number"}, "default": [1, "2"]}),
            "\"2\" is text, not a number",
        ),
        (
            "settings",
            json!({"type": {"list": "playlist"}, "default": ["victory", null]}),
            "an item of the list is empty",
        ),
    ] {
        let mut item = declared;
        item["name"] = json!("x");
        let kind = part.trim_end_matches('s');
        let game: GameDefinition =
            serde_json::from_value(json!({"name": "test", part: [item]})).unwrap();
        assert_eq!(problem(game.check()), format!("{kind} 'x': {expected}"));
    }
}

fn hunt() -> Json {
    json!({
        "name": "hunt",
        "settings": [
            {"name": "words", "type": {"list": "text"}, "default": ["red, green", "blue"]},
            {"name": "hint", "type": {"choice": ["none", "some"]}},
            {"name": "mark", "type": "emoji", "default": "✅"},
            {"name": "prize", "type": "playlist"},
            {"name": "solver", "type": "role"},
        ],
        "vars": [
            {"name": "found", "type": {"list": "text"}, "initial": ["start"]},
            {"name": "last", "type": "time"},
            {"name": "winner role", "type": "role"},
            {"name": "helpers", "type": {"list": "user"}},
        ],
        "triggers": [{"on": "message", "rules": [
            {
                "conditions": [{"left": {"message": "text"}, "op": "equals", "right": {"value": "reset"}}],
                "actions": [{"type": "reset", "var": "found"}, {"type": "reset", "var": "winner role"}],
            },
            {
                "conditions": [{"left": {"message": "text"}, "op": "equals", "right": {"value": "drop"}}],
                "actions": [{"type": "remove", "var": "found", "value": {"value": " Start "}}],
            },
            {
                "conditions": [{"left": {"setting": "words"}, "op": "contains", "right": {"message": "text"}}],
                "actions": [
                    {"type": "add", "var": "found", "value": {"message": "text"}},
                    {"type": "set", "var": "last", "value": "now"},
                    {"type": "set", "var": "winner role", "value": {"setting": "solver"}},
                    {"type": "react", "emoji": {"setting": "mark"}},
                    {"type": "send", "text": "{found}|{winner role}|{prize}|{hint}"},
                ],
            },
        ]}],
    })
}

#[test]
fn rules_change_lists_times_and_guild_values() {
    let settings = json!({"solver": "7", "mark": "<:blob:9>"});
    let mut game = place(hunt(), settings).unwrap();
    assert_eq!(state(&*game)["settings"]["prize"], Json::Null);
    assert_eq!(
        state(&*game)["vars"],
        json!({"found": ["start"], "last": null, "winner role": null, "helpers": []})
    );
    for _ in 0..2 {
        assert_eq!(
            described(game.handle(&message(" Red, Green"))),
            ["react <:blob:9>", "send start, Red, Green|<@&7>||none"]
        );
    }
    let vars = &state(&*game)["vars"];
    assert_eq!(vars["found"], json!(["start", "Red, Green"]));
    assert_eq!(vars["winner role"], "7");
    let last: chrono::DateTime<chrono::Utc> = serde_json::from_value(vars["last"].clone()).unwrap();
    assert!((chrono::Utc::now() - last).num_seconds() < 60);

    let mut game = load(&state(&*game));
    game.handle(&message("drop"));
    assert_eq!(state(&*game)["vars"]["found"], json!(["Red, Green"]));
    game.handle(&message("reset"));
    let vars = &state(&*game)["vars"];
    assert_eq!(vars["found"], json!(["start"]));
    assert_eq!(vars["winner role"], Json::Null);
}

#[test]
fn comparisons_fit_their_types() {
    let all = [
        "equals",
        "more_than",
        "less_than",
        "contains",
        "is_one_letter",
        "is_yes",
        "is_no",
        "is_empty",
    ];
    for (ty, fitting) in [
        (
            json!("text"),
            &["equals", "contains", "is_one_letter", "is_empty"][..],
        ),
        (json!("duration"), &["equals", "more_than", "less_than"]),
        (json!("yes_no"), &["is_yes", "is_no"]),
        (json!({"choice": ["a"]}), &["equals"]),
        (json!("time"), &["is_empty"]),
        (json!("user"), &["equals", "is_empty"]),
        (json!("emoji"), &["equals", "is_empty"]),
        (json!("playlist"), &["equals", "is_empty"]),
        (json!({"list": "number"}), &["contains", "is_empty"]),
    ] {
        let ty: Type = serde_json::from_value(ty).unwrap();
        let fits: Vec<_> = all
            .into_iter()
            .filter(|op| {
                let op: Comparison = serde_json::from_value(json!(op)).unwrap();
                op.fits(&ty)
            })
            .collect();
        assert_eq!(fits, fitting, "{ty:?}");
    }
}

#[test]
fn slots_take_only_what_their_type_allows() {
    let when = |left: &str, op: &str, right: Json| json!({"conditions": [{"left": {"setting": left}, "op": op, "right": right}]});
    let act = |action: Json| json!({"actions": [action]});
    for (rule, expected) in [
        (
            when("solver", "equals", json!({"value": "7"})),
            "a role cannot be typed in",
        ),
        (
            json!({"conditions": [
                {"left": {"var": "helpers"}, "op": "contains", "right": {"value": "7"}},
            ]}),
            "a user cannot be typed in",
        ),
        (
            when("hint", "equals", json!({"value": "lots"})),
            "\"lots\" is not one of the options",
        ),
        (
            when("mark", "equals", json!({"value": "<:blob:9>"})),
            "'<:blob:9>' is not a standard emoji",
        ),
        (
            when("words", "contains", json!({"setting": "prize"})),
            "'prize' is a playlist, not text",
        ),
        (
            act(json!({"type": "add", "var": "last", "value": {"value": "x"}})),
            "'last' is a time, not a list",
        ),
        (
            act(json!({"type": "add", "var": "found", "value": {"value": 1}})),
            "1 is a number, not text",
        ),
        (
            act(json!({"type": "set", "var": "found", "value": {"value": []}})),
            "'found' is a list, not a single value",
        ),
        (
            act(json!({"type": "set", "var": "last", "value": {"value": "2026-01-02T03:04:05Z"}})),
            "a time cannot be typed in",
        ),
        (
            act(json!({"type": "increase", "var": "found", "by": "now"})),
            "'found' is a list, not a number",
        ),
        (
            act(json!({"type": "react", "emoji": "now"})),
            "now is a time, not an emoji",
        ),
        (
            act(json!({"type": "reset", "var": "gone"})),
            "there is no var 'gone'",
        ),
    ] {
        let mut game = hunt();
        game["triggers"][0]["rules"] = json!([rule]);
        let game: GameDefinition = serde_json::from_value(game).unwrap();
        assert_eq!(
            problem(game.check()),
            format!("player's message, rule 1: {expected}")
        );
    }
}

#[test]
fn guild_values_are_required_and_must_be_the_guilds() {
    let mut game = hunt();
    let mods = json!({"name": "mods", "type": {"list": "role"}});
    game["settings"].as_array_mut().unwrap().push(mods);
    for (settings, expected) in [
        (
            json!({"mods": ["7"]}),
            "setting 'solver': a role must be filled in",
        ),
        (
            json!({"solver": "7", "mods": []}),
            "setting 'mods': a role must be filled in",
        ),
        (
            json!({"solver": "Admin", "mods": ["7"]}),
            "setting 'solver': \"Admin\" is not a role",
        ),
    ] {
        assert_eq!(problem(place(game.clone(), settings)), expected);
    }

    let guild: Guild = serde_json::from_value(json!({
        "id": "1", "name": "Night Shift", "owner_id": "8", "afk_timeout": 60,
        "verification_level": 0, "default_message_notifications": 0,
        "explicit_content_filter": 0, "features": [], "mfa_level": 0,
        "system_channel_flags": 0, "premium_tier": 0, "preferred_locale": "en-US",
        "nsfw_level": 0, "stickers": [], "premium_progress_bar_enabled": false,
        "joined_at": "2026-01-02T03:04:05Z", "large": false, "unavailable": false,
        "member_count": 1, "voice_states": [], "channels": [], "threads": [], "presences": [],
        "stage_instances": [], "guild_scheduled_events": [],
        "roles": [{
            "id": "7", "name": "Solver", "color": 0, "colors": {"primary_color": 0}, "hoist": false,
            "managed": false, "mentionable": false, "permissions": "0", "position": 1,
        }],
        "emojis": [{"id": "9", "name": "blob"}],
        "members": [],
    }))
    .unwrap();
    for (mark, solver, moderator, expected) in [
        ("<:blob:9>", "7", "7", None),
        ("👀", "7", "7", None),
        (
            "<:blob:10>",
            "7",
            "7",
            Some("setting 'mark': '<:blob:10>' is not an emoji of this server"),
        ),
        (
            "✅",
            "8",
            "7",
            Some("setting 'solver': '<@&8>' is not a role of this server"),
        ),
        (
            "✅",
            "7",
            "8",
            Some("setting 'mods': '<@&8>' is not a role of this server"),
        ),
    ] {
        let settings = json!({"mark": mark, "solver": solver, "mods": [moderator]});
        let checked = place(game.clone(), settings).unwrap().check_guild(&guild);
        assert_eq!(checked.err().map(|e| format!("{e:#}")).as_deref(), expected);
    }
}

fn formula(op: &str, args: &[Json]) -> Json {
    json!({"formula": {"op": op, "args": args}})
}

/// A game with a var or setting of several types, and one named value.
fn game_naming(slot: &Json) -> GameDefinition {
    serde_json::from_value(json!({
        "name": "test",
        "settings": [
            {"name": "words", "type": {"list": "text"}, "default": [" Red ", "blue"]},
            {"name": "hint", "type": {"choice": ["none", "some"]}},
            {"name": "prize", "type": "playlist"},
        ],
        "vars": [
            {"name": "score", "type": "number", "initial": 2},
            {"name": "sums", "type": {"list": "number"}, "initial": [4, 8]},
            {"name": "last", "type": "time"},
            {"name": "winner", "type": "user"},
        ],
        "named": [{"name": "result", "formula": slot}],
    }))
    .unwrap()
}

#[test]
fn formulas_work_out_their_value() {
    let score = || json!({"var": "score"});
    let words = || json!({"setting": "words"});
    let last = || json!({"var": "last"});
    let value = |json: Json| json!({"value": json});
    let since = || formula("seconds_since", &[last()]);
    let pick = |yes: bool| {
        formula(
            "if",
            &[
                value(json!(yes)),
                json!({"setting": "hint"}),
                value(json!("some")),
            ],
        )
    };
    let game = |slot: &Json| {
        let game = game_naming(slot);
        game.check().unwrap_or_else(|e| panic!("{slot}: {e:#}"));
        game
    };
    let now = chrono::DateTime::from_timestamp(1000, 500_000_000).unwrap();
    let result = |slot: &Json, last: Json| {
        let game = game(slot);
        let settings = game.fill_settings(&StoredValues::new()).unwrap();
        let mut vars = game.initial_vars().unwrap();
        vars.insert("last".to_string(), last);
        named_results(&game, &settings, &vars, now)
            .remove("result")
            .unwrap()
    };
    for (slot, expected) in [
        (formula("count", &[words()]), json!(2.0)),
        (formula("lower", &[value(json!(" A b "))]), json!("a b")),
        (formula("equals", &[words(), words()]), json!(true)),
        (formula("equals", &[last(), json!("now")]), json!(false)),
        (
            formula("contains", &[words(), value(json!("RED"))]),
            json!(true),
        ),
        (
            formula("contains", &[value(json!("a cat")), value(json!("dog"))]),
            json!(false),
        ),
        (formula("plus", &[score(), value(json!(0.5))]), json!(2.5)),
        (formula("minus", &[score(), value(json!(5))]), json!(-3.0)),
        (formula("times", &[score(), score()]), json!(4.0)),
        (formula("divide", &[value(json!(1)), score()]), json!(0.5)),
        (
            formula("item", &[score(), json!({"var": "sums"})]),
            json!(8.0),
        ),
        (pick(true), json!("none")),
        (pick(false), json!("some")),
        (
            formula(
                "count",
                &[formula("if", &[value(json!(true)), words(), words()])],
            ),
            json!(2.0),
        ),
    ] {
        assert_eq!(
            result(&slot, Json::Null),
            NamedResult::Value(expected),
            "{slot}"
        );
    }
    for (slot, problem) in [
        (
            formula("divide", &[score(), value(json!(0))]),
            "a number is divided by zero",
        ),
        (
            formula("item", &[value(json!(0)), words()]),
            "the list has no item 0",
        ),
        (
            formula("item", &[value(json!(1.5)), words()]),
            "the list has no item 1.5",
        ),
        (
            formula("item", &[value(json!(3)), words()]),
            "the list has no item 3",
        ),
        (since(), "the number is infinite"),
        (
            formula("minus", &[since(), since()]),
            "'minus' has no result for infinite numbers",
        ),
        (
            formula("lower", &[json!({"message": "text"})]),
            "'message text' needs a player's message",
        ),
    ] {
        let expected = NamedResult::Problem(problem.to_string());
        assert_eq!(result(&slot, Json::Null), expected, "{slot}");
    }
    assert_eq!(
        result(&since(), json!("1970-01-01T00:16:00Z")),
        NamedResult::Value(json!(40.5))
    );
}

#[test]
fn formulas_take_only_what_fits() {
    let words = || json!({"setting": "words"});
    let value = |json: Json| json!({"value": json});
    for (slot, expected) in [
        (json!({"var": "score"}), "'score' is not a formula"),
        (formula("count", &[]), "'count of' has 0 values, not 1"),
        (
            formula("count", &[json!({"var": "score"})]),
            "'score' is a number, not a list",
        ),
        (formula("lower", &[words()]), "'words' is a list, not text"),
        (
            formula("plus", &[value(json!(1)), value(json!("2"))]),
            "\"2\" is text, not a number",
        ),
        (
            formula("seconds_since", &[value(json!(1))]),
            "a time cannot be typed in",
        ),
        (
            formula("contains", &[json!({"var": "score"}), value(json!(1))]),
            "'contains' does not fit a number",
        ),
        (
            formula("contains", &[words(), formula("count", &[words()])]),
            "'count of' is a number, not text",
        ),
        (
            formula("equals", &[json!({"setting": "hint"}), value(json!("all"))]),
            "\"all\" is not one of the options",
        ),
        (
            formula("equals", &[json!({"var": "winner"}), value(json!("7"))]),
            "a user cannot be typed in",
        ),
        (
            formula("if", &[value(json!(true)), words(), json!({"var": "sums"})]),
            "'sums' holds a number, not text",
        ),
        (
            formula("if", &[value(json!(1)), words(), words()]),
            "1 is a number, not a yes/no value",
        ),
        (
            formula(
                "if",
                &[
                    value(json!(true)),
                    value(json!(1)),
                    formula("lower", &[value(json!(""))]),
                ],
            ),
            "'trimmed and lowercased' is text, not a number",
        ),
    ] {
        assert_eq!(
            problem(game_naming(&slot).check()),
            format!("named value 'result': {expected}")
        );
    }

    let rule = |action: Json| json!({"actions": [action]});
    let typed_branches = formula(
        "if",
        &[
            value(json!(true)),
            value(json!("victory")),
            json!({"setting": "prize"}),
        ],
    );
    for (on, rule, expected) in [
        (
            "message",
            rule(
                json!({"type": "react", "emoji": formula("if", &[value(json!(true)), value(json!("✅")), value(json!("no"))])}),
            ),
            Some("player's message, rule 1: 'no' is not a standard emoji"),
        ),
        (
            "message",
            json!({"conditions": [{"left": {"setting": "prize"}, "op": "equals", "right": typed_branches}]}),
            None,
        ),
        (
            "activated",
            rule(json!({"type": "set", "var": "score", "value": formula("count", &[words()])})),
            None,
        ),
        (
            "activated",
            rule(json!({"type": "send", "text": "{result}"})),
            Some("turned on, rule 1: 'result' needs a player's message"),
        ),
        (
            "activated",
            json!({"conditions": [{"left": formula("equals", &[json!({"named": "result"}), value(json!("a"))]), "op": "is_yes"}]}),
            Some("turned on, rule 1: 'result' needs a player's message"),
        ),
    ] {
        let mut game = serde_json::to_value(game_naming(&formula(
            "lower",
            &[json!({"message": "text"})],
        )))
        .unwrap();
        game["triggers"] = json!([{"on": on, "rules": [rule]}]);
        let game: GameDefinition = serde_json::from_value(game).unwrap();
        assert_eq!(
            game.check().err().map(|e| format!("{e:#}")).as_deref(),
            expected
        );
    }
}

#[test]
fn formulas_that_never_end_or_take_too_long_are_errors() {
    let read = |name: &str| json!({"named": name});
    let chain = |length: usize, args: &dyn Fn(&str) -> Vec<Json>| {
        (0..length)
            .map(|index| {
                let next = if index + 1 == length {
                    vec![json!({"value": 1}), json!({"value": 1})]
                } else {
                    args(&format!("n{}", index + 1))
                };
                json!({"name": format!("n{index}"), "formula": formula("plus", &next)})
            })
            .collect::<Vec<_>>()
    };
    let once = |name: &str| vec![read(name), json!({"value": 1})];
    let twice = |name: &str| vec![read(name), read(name)];
    let too_deep = "formulas are nested more than 30 deep, counting named values";
    let nested = (0..31).fold(json!({"value": 1}), |slot, _| {
        formula("plus", &[slot, json!({"value": 1})])
    });
    let reversed: Vec<_> = chain(31, &once).into_iter().rev().collect();
    for (named, expected) in [
        (
            json!([{"name": "a", "formula": formula("lower", &[read("a")])}]),
            Some("'a' reads itself"),
        ),
        (
            json!([
                {"name": "a", "formula": formula("lower", &[read("b")])},
                {"name": "b", "formula": formula("if", &[json!({"value": true}), read("a"), read("a")])},
            ]),
            Some("'a' reads itself"),
        ),
        (
            json!([{"name": "a", "formula": formula("lower", &[read("gone")])}]),
            Some("there is no named value 'gone'"),
        ),
        (json!(chain(30, &once)), None),
        (json!(chain(5000, &once)), Some(too_deep)),
        (json!(reversed), Some(too_deep)),
        (json!([{"name": "a", "formula": nested}]), Some(too_deep)),
        (
            json!(chain(25, &twice)),
            Some("the formula reads more than 1000 values, counting named values"),
        ),
    ] {
        let game: GameDefinition =
            serde_json::from_value(json!({"name": "test", "named": named})).unwrap();
        let found = game.check().err().map(|e| e.root_cause().to_string());
        assert_eq!(found.as_deref(), expected);
    }
}

#[test]
fn rules_read_formulas_and_named_values() {
    let game = include_str!("../../../portal/preview/fixtures/games/combination-lock.json");
    let game: Json = serde_json::from_str(game).unwrap();
    let mut running = place(game.clone(), json!({"cooldown": 0})).unwrap();
    for (said, reaction, progress) in [
        (" RED", "react ✅", 1.0),
        ("blue", "react ❌", 0.0),
        ("red", "react ✅", 1.0),
        ("green", "react ✅", 2.0),
    ] {
        assert_eq!(described(running.handle(&message(said))), [reaction]);
        assert_eq!(state(&*running)["vars"]["progress"], progress);
    }

    let mut running = place(game, json!({"cooldown": 60})).unwrap();
    let results = running.named_results();
    assert_eq!(
        results["wait"],
        NamedResult::Problem("the number is infinite".to_string())
    );
    assert_eq!(results["next step"], NamedResult::Value(json!("red")));
    running.handle(&message("red"));
    let replies = described(running.handle(&message("green")));
    assert!(replies[0].starts_with("reply Wait 59.") || replies[0] == "reply Wait 60 seconds.");
    let NamedResult::Value(wait) = &load(&state(&*running)).named_results()["wait"] else {
        panic!("the remaining wait is a number");
    };
    assert!((59.0..=60.0).contains(&wait.as_f64().unwrap()));
}

#[test]
fn rules_read_who_wrote_the_message_and_to_whom() {
    let rule = json!({
        "conditions": [{"left": {"message": "replies_to_bot"}, "op": "is_yes"}],
        "actions": [
            {"type": "set", "var": "last", "value": {"message": "author"}},
            {"type": "add", "var": "helpers", "value": formula("item", &[json!({"value": 1}), json!({"message": "mentions"})])},
            {"type": "send", "text": "{message author} with {message mentions}: {replies to the bot}"},
        ],
    });
    let vars = json!([
        {"name": "last", "type": "user"},
        {"name": "helpers", "type": {"list": "user"}},
    ]);
    let mut game = place(game_with(vars, "message", rule), json!({})).unwrap();
    let mut incoming = message("hi");
    incoming.mentions = vec![
        Mention::Role(RoleId::new(3)),
        Mention::User(UserId::new(4)),
        Mention::User(UserId::new(5)),
    ];
    for replied_to in [RepliedTo::None, RepliedTo::User(UserId::new(4))] {
        incoming.replied_to = replied_to;
        assert_eq!(described(game.handle(&incoming)), [""; 0]);
    }
    incoming.replied_to = RepliedTo::Bot;
    assert_eq!(
        described(game.handle(&incoming)),
        ["send <@2> with <@4>, <@5>: yes"]
    );
    assert_eq!(
        state(&*game)["vars"],
        json!({"last": "2", "helpers": ["4"]})
    );
}

#[test]
fn actions_wait_and_run_inside_ifs() {
    let when = |var: &str| json!({"left": {"var": var}, "op": "is_yes"});
    let shout = |var: &str, text: &str| json!({"type": "if", "condition": when(var), "actions": [{"type": "send", "text": text}]});
    let after = |seconds: f64| json!({"type": "unreact", "emoji": {"value": "✅"}, "delay": {"value": seconds}});
    let rule = json!({"actions": [
        {"type": "send", "text": "{count}", "delay": {"var": "count"}},
        {"type": "increase", "var": "count", "by": {"value": 1}},
        {"type": "send", "text": "{count}", "reply": true, "delay": {"var": "count"}},
        {"type": "send", "text": "{nothing} \n"},
        after(-3.0),
        shout("no", "never"),
        {"type": "if", "condition": when("yes"), "actions": [
            {"type": "set", "var": "no", "value": {"value": true}},
            shout("no", "both"),
        ]},
    ]});
    let vars = json!([
        {"name": "count", "type": "number", "initial": 2},
        {"name": "nothing", "type": "text"},
        {"name": "yes", "type": "yes_no", "initial": true},
        {"name": "no", "type": "yes_no"},
    ]);
    let mut game = place(game_with(vars, "message", rule), json!({})).unwrap();
    assert_eq!(
        described(game.handle(&message(""))),
        [
            "send 2, wait 2",
            "reply 3, wait 3",
            "unreact ✅",
            "send both"
        ]
    );
}

#[test]
fn what_a_rule_cannot_do_undoes_it() {
    let number = |value: f64| json!({"value": value});
    let since = formula("seconds_since", &[json!({"var": "last"})]);
    let countdown = |remaining: &Json| json!({"type": "countdown", "remaining": remaining, "total": number(9.0)});
    let command = |command: &str, fields: Json| json!({"type": "command", "command": command, "fields": fields});
    let timer = |seconds: &Json| json!({"type": "start_timer", "timer": "a", "seconds": seconds});
    for (action, runs) in [
        (timer(&number(-1.0)), true),
        (timer(&since), false),
        (
            timer(&formula("times", &[number(1e200), number(1.0)])),
            false,
        ),
        (countdown(&number(1e300)), true),
        (countdown(&since), false),
        (
            json!({"type": "react", "emoji": {"value": "✅"}, "delay": since}),
            false,
        ),
        (
            json!({"type": "react", "emoji": {"value": "✅"}, "delay": formula("times", &[number(1e200), number(2.0)])}),
            false,
        ),
        (json!({"type": "send", "text": "{long}"}), true),
        (json!({"type": "send", "text": "{long}."}), false),
        (
            command("tts_message", json!({"message": {"value": "{long}."}})),
            true,
        ),
        (
            command("tts_message", json!({"message": {"value": "{blank}"}})),
            false,
        ),
        (
            command(
                "send_message",
                json!({"channel_id": {"setting": "room"}, "content": {"value": "{long}"}}),
            ),
            true,
        ),
        (
            command(
                "send_message",
                json!({"channel_id": {"setting": "room"}, "content": {"value": "{long}."}}),
            ),
            false,
        ),
        (
            command("play_track", json!({"filename": {"var": "blank"}})),
            false,
        ),
        (
            command(
                "send_message",
                json!({"channel_id": {"var": "channel"}, "content": {"value": "hi"}}),
            ),
            false,
        ),
        (
            command(
                "force_idle",
                json!({"duration": formula("minus", &[number(0.0), number(1.0)])}),
            ),
            false,
        ),
        (
            command(
                "force_idle",
                json!({"duration": formula("times", &[number(1e10), number(1e9)])}),
            ),
            false,
        ),
        (
            command("set_signal_preset", json!({"tier": {"var": "long"}})),
            false,
        ),
        (
            command(
                "set_channel_status",
                json!({
                    "tier": {"value": "manual"},
                    "status": {"value": "fixed"},
                    "text": {"var": "blank"},
                }),
            ),
            false,
        ),
    ] {
        let vars = json!([
            {"name": "last", "type": "time"},
            {"name": "long", "type": "text", "initial": "é".repeat(2000)},
            {"name": "blank", "type": "text"},
            {"name": "channel", "type": "channel"},
            {"name": "ran", "type": "yes_no"},
        ]);
        let rule = json!({"actions": [
            {"type": "set", "var": "ran", "value": {"value": true}},
            action,
        ]});
        let mut game = game_with(vars, "message", rule);
        game["settings"] = json!([{"name": "room", "type": "channel"}]);
        let mut game = place(game, json!({"room": "7"})).unwrap();
        assert_eq!(
            game.handle(&message("")).len(),
            usize::from(runs),
            "{action}"
        );
        assert_eq!(state(&*game)["vars"]["ran"], runs);
    }
}

#[test]
fn a_failed_if_counts_as_false() {
    let game = game_with(
        json!([{"name": "last", "type": "time"}]),
        "message",
        json!({"actions": [
            {
                "type": "if",
                "condition": {
                    "left": formula("item", &[json!({"value": 1}), json!({"message": "mentions"})]),
                    "op": "is_empty",
                    "not": true,
                },
                "actions": [{"type": "deactivate"}],
            },
            {"type": "send", "text": "after"},
        ]}),
    );
    let mut game = place(game, json!({})).unwrap();
    assert_eq!(described(game.handle(&message(""))), ["send after"]);
}

#[test]
fn a_countdown_ticks_for_each_twelfth() {
    let ticks = |remaining: f64, total: f64| described(Countdown { remaining, total }.responses());
    assert_eq!(
        ticks(30.0, 120.0),
        ["react 🕑", "tick 2, wait 10", "tick 1, wait 20"]
    );
    assert_eq!(ticks(12.0, 1.0).len(), 12);
    for (remaining, total, responses) in [
        (0.0, 0.0, 1),
        (-5.0, -60.0, 1),
        (-5.0, 60.0, 1),
        (12.0, 0.0, 12),
        (1e308, 1e308, 1),
        (1.0, 1e308, 1),
        (f64::INFINITY, f64::INFINITY, 1),
        (f64::NAN, f64::NAN, 1),
    ] {
        assert_eq!(
            ticks(remaining, total).len(),
            responses,
            "{remaining} of {total}"
        );
    }
}

#[test]
fn turning_off_drops_nothing_that_still_waits() {
    let game = json!({
        "name": "test",
        "triggers": [
            {"on": "message", "rules": [
                {
                    "conditions": [{"left": {"message": "text"}, "op": "equals", "right": {"value": "stop"}}],
                    "actions": [
                        {"type": "deactivate"},
                        {"type": "send", "text": "late", "delay": {"value": 60}},
                        {"type": "send", "text": "stopping"},
                    ],
                },
                {"actions": [
                    {"type": "send", "text": "second", "delay": {"value": 60}},
                    {"type": "react", "emoji": {"value": "✅"}, "delay": {"value": 30}},
                ]},
            ]},
            {"on": "deactivated", "rules": [
                {"actions": [{"type": "send", "text": "bye", "delay": {"value": 5}}]},
            ]},
        ],
    });
    let mut binding = bound(game, json!({}));
    let target = MessageId::new(9);
    let say = |binding: &mut MessagerBinding, text: &str| {
        let responses = binding.handler.handle(&message(text));
        let ready = binding.extract_ready(target, responses);
        ready
            .iter()
            .map(|(_, action)| described_action(action))
            .collect::<Vec<_>>()
    };
    let waiting = |binding: &MessagerBinding| {
        binding
            .pending
            .iter()
            .map(|pending| described_action(&pending.action))
            .collect::<Vec<_>>()
    };
    assert!(binding.activate(true).is_empty());
    assert!(say(&mut binding, "go").is_empty());

    let saved = serde_json::to_string(&binding).unwrap();
    let mut restored: MessagerBinding = serde_json::from_str(&saved).unwrap();
    for pending in &mut restored.pending {
        pending.deadline -= Duration::from_secs(120);
    }
    let ready: Vec<_> = restored.get_ready_actions().into();
    assert_eq!(
        ready
            .iter()
            .map(|(to, action)| (*to, described_action(action)))
            .collect::<Vec<_>>(),
        [
            (target, "react ✅".to_string()),
            (target, "send second".to_string())
        ]
    );

    let countdown = Countdown {
        remaining: 20.0,
        total: 120.0,
    };
    binding.extract_ready(target, countdown.responses());
    assert_eq!(say(&mut binding, "stop"), ["active false", "send stopping"]);
    assert_eq!(
        waiting(&binding),
        ["send second", "react ✅", "tick 1", "send late"]
    );
    assert!(binding.activate(false).is_empty());
    assert_eq!(
        waiting(&binding),
        ["send second", "react ✅", "tick 1", "send late", "send bye"]
    );
    assert!(binding.pending[4].deadline <= SystemTime::now() + Duration::from_secs(5));
}

/// Runs the actions as the bot would, and describes the ones that Discord would see.
fn run(binding: &mut MessagerBinding, mut ready: VecDeque<(MessageId, Action)>) -> Vec<String> {
    let mut seen = Vec::new();
    while let Some((target, action)) = ready.pop_front() {
        match action {
            Action::Activate(active) => ready.extend(binding.activate(active)),
            Action::StartTimer { timer, length } => binding.start_timer(timer, length),
            Action::CancelTimer(timer) => binding.cancel_timer(&timer),
            Action::TimerFinished(timer) => {
                let responses = binding.handler.timer_finished(&timer);
                ready.extend(binding.extract_ready(target, responses));
            }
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

/// Moves every deadline closer instead of waiting.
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

fn restarted(binding: &MessagerBinding) -> MessagerBinding {
    serde_json::from_str(&serde_json::to_string(binding).unwrap()).unwrap()
}

#[test]
fn timed_hints_play_through() {
    let path = format!(
        "{}/examples/games/timed-hints.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let game: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let settings = json!({"riddle": "What?", "answer": "tuna", "hints": ["fish", "tin"], "hint wait": 60, "time limit": 300});
    let mut game = bound(game, settings);
    assert_eq!(turn(&mut game, true), ["send What?"]);
    assert_eq!(pass(&mut game, 59), [""; 0]);
    assert_eq!(pass(&mut game, 1), ["send Hint 1: fish"]);
    assert_eq!(say(&mut game, "cod"), [""; 0]);

    let mut solved = restarted(&game);
    assert_eq!(pass(&mut solved, 100), ["send Hint 2: tin"]);
    assert_eq!(
        say(&mut solved, "a tuna"),
        ["react ✅", "reply Solved with 0 hints left!"]
    );
    assert!(!solved.active && solved.pending.is_empty());
    assert_eq!(turn(&mut solved, true), ["send What?"]);
    assert_eq!(pass(&mut solved, 60), ["send Hint 1: fish"]);

    assert_eq!(pass(&mut game, 60), ["send Hint 2: tin"]);
    assert_eq!(pass(&mut game, 60), [""; 0]);
    assert_eq!(
        pass(&mut game, 120),
        ["send Time is up! The answer was tuna."]
    );
    assert!(!game.active && game.pending.is_empty());
}

#[test]
fn timers_restart_cancel_and_end_with_the_game() {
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
                on("start", json!([start(" a ", 10.0), start("b", 10.0)])),
                on("cancel", json!([{"type": "cancel_timer", "timer": "a "}])),
                on("loop", json!([start("loop", 0.0)])),
                on("stop", json!([start("a", 10.0), {"type": "deactivate"}, start("b", 10.0)])),
            ]},
            {"on": "deactivated", "rules": [{"actions": [start("a", 0.0), {"type": "send", "text": "bye"}]}]},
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

    assert_eq!(turn(&mut game, false), ["send bye"]);
    assert!(game.pending.is_empty());
    turn(&mut game, true);
    assert_eq!(say(&mut game, "stop"), ["send bye"]);
    assert!(game.pending.is_empty());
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
            game.active = true;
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
