use super::definition::GameDefinition;
use super::definition::{Comparison, GameDefinition, RuleAction, TextPart, text_parts};
use super::running_game::RunningGame;
use super::value::{Type, Value};
use crate::messagers::{Action, IncomingMessage, Messager, RepliedTo, Response};
use crate::state::cached_user_name;
use serde_json::{Value as Json, json};
use serenity::cache::Cache;
use serenity::model::event::GuildCreateEvent;
use serenity::model::guild::Guild;
use serenity::model::id::{GuildId, MessageId, UserId};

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

fn game_with(vars: Json, on: &str, rule: Json) -> Json {
    json!({"name": "test", "vars": vars, "triggers": [{"on": on, "rules": [rule]}]})
}

fn problem(result: anyhow::Result<impl Sized>) -> String {
    format!("{:#}", result.err().expect("there is a problem"))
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
        described(game.handle(&message(" SwordFish "))),
        [
            "react ✅",
            "active false",
            "reply SwordFish it is, after 1 misses"
        ]
    );
    assert_eq!(described(game.activated(false)), ["send solved: yes"]);
}

#[test]
fn placing_and_configuring_check_the_settings() {
    for (settings, expected) in [
        (
            json!({"limit": "ten"}),
            "setting 'limit': \"ten\" is text, not a duration",
        ),
        (
            json!({"answer": null}),
            "setting 'answer': null is empty, not text",
        ),
        (json!({"colour": "red"}), "there is no setting 'colour'"),
    ] {
        assert_eq!(problem(place(lock(), settings.clone())), expected);
        let mut game = place(lock(), json!({"answer": "tuna"})).unwrap();
        assert_eq!(problem(game.configure(settings)), expected);
        assert_eq!(
            serde_json::to_value(&game).unwrap()["settings"]["answer"],
            "tuna"
        );
    }
    let mut game = place(lock(), json!({"answer": "tuna"})).unwrap();
    game.handle(&message("cod"));
    game.configure(json!({"limit": 5})).unwrap();
    let state = serde_json::to_value(&game).unwrap();
    assert_eq!(
        state["settings"],
        json!({"answer": "swordfish", "reward": "", "limit": 5.0})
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
            "var 'a': null is not text, a number or a yes/no value",
        ),
        (
            json!({"triggers": [{"on": "activated"}, {"on": "activated"}]}),
            "turned on: a game can have this trigger only once",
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
    assert_eq!(Value::Number(2.0).to_string(), "2");
    assert_eq!(Value::Number(2.5).to_string(), "2.5");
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

fn guild() -> Json {
    json!({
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
        "members": [{
            "user": {"id": "8", "username": "sam", "discriminator": "0"},
            "nick": "Sammy", "roles": [], "deaf": false, "mute": false, "flags": 0,
        }],
    })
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

    let guild: Guild = serde_json::from_value(guild()).unwrap();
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

#[test]
fn users_in_vars_have_the_names_the_bot_knows() {
    let mut saved = state(&*place(hunt(), json!({"solver": "7"})).unwrap());
    assert!(load(&saved).users().is_empty());
    saved["vars"]["helpers"] = json!(["8", "9"]);
    let users: Vec<_> = load(&saved).users().into_iter().collect();
    assert_eq!(users, [UserId::new(8), UserId::new(9)]);

    let cache = Cache::new();
    cache.update(&mut serde_json::from_value::<GuildCreateEvent>(guild()).unwrap());
    for (guild_id, user_id, name) in [(1, 8, Some("Sammy")), (2, 8, Some("sam")), (1, 9, None)] {
        let found = cached_user_name(&cache, GuildId::new(guild_id), UserId::new(user_id));
        assert_eq!(found.as_deref(), name);
    }
}
