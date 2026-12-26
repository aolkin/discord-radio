use super::definition::{RuleAction, TextPart, text_parts};
use super::running_game::RunningGame;
use super::value::Value;
use crate::messagers::{Action, IncomingMessage, Messager, RepliedTo, Response};
use serde_json::{Value as Json, json};
use serenity::model::id::{MessageId, UserId};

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
        "name": "passphrase-lock",
        "settings": [
            {"name": "answer", "type": "text", "default": "swordfish"},
            {"name": "reward", "type": "text"},
            {"name": "limit", "type": "duration", "default": 2},
        ],
        "vars": [
            {"name": "misses", "type": "number"},
            {"name": "solved", "type": "yes_no"},
        ],
        "triggers": [
            {"on": "turned_on", "rules": [{"actions": [{"type": "send", "text": "Say the word"}]}]},
            {"on": "turned_off", "rules": [
                {"actions": [{"type": "send", "text": "solved: {solved}"}]},
            ]},
            {"on": "message", "rules": [
                {
                    "conditions": [{"left": {"message": "text"}, "op": "is_empty"}],
                },
                {
                    "conditions": [
                        {"left": {"message": "text"}, "op": "equals", "right": {"setting": "answer"}},
                    ],
                    "actions": [
                        {"type": "react", "emoji": {"value": "✅"}},
                        {"type": "set", "var": "solved", "value": {"value": true}},
                        {"type": "turn_off"},
                        {"type": "send", "text": "{ message text } it is, after {misses} misses", "reply": true},
                    ],
                },
                {
                    "actions": [
                        {"type": "send", "text": "was {misses}"},
                        {"type": "increase", "var": "misses", "by": {"value": 1}},
                        {"type": "send", "text": "now {misses} of {limit}"},
                    ],
                },
            ]},
        ],
    })
}

fn load(handler: &Json) -> Box<dyn Messager> {
    serde_json::from_value(handler.clone()).unwrap()
}

fn place(game: Json, settings: Json) -> anyhow::Result<Box<dyn Messager>> {
    let mut handler = load(&json!({"type": "Game", "game": game, "settings": settings}));
    handler.place()?;
    Ok(handler)
}

fn game_with(vars: Json, on: &str, rule: Json) -> Json {
    json!({"name": "test", "vars": vars, "triggers": [{"on": on, "rules": [rule]}]})
}

fn problem(result: anyhow::Result<impl Sized>) -> String {
    format!("{:#}", result.err().expect("the game has a problem"))
}

fn described(responses: Vec<Response>) -> Vec<String> {
    responses
        .into_iter()
        .map(|response| match response.action {
            Action::Message(message) if message.reply => {
                format!("reply {}", message.contents.content)
            }
            Action::Message(message) => format!("send {}", message.contents.content),
            Action::AddReaction(emoji) => format!("react {emoji}"),
            Action::Activate(active) => format!("active {active}"),
            action => panic!("unexpected {action:?}"),
        })
        .collect()
}

#[test]
fn a_game_plays_through_and_survives_a_restart() {
    let mut game = place(lock(), json!({"reward": "gold"})).unwrap();
    let state = serde_json::to_value(&game).unwrap();
    assert_eq!(
        state["settings"],
        json!({"answer": "swordfish", "reward": "gold", "limit": 2.0})
    );
    assert_eq!(state["vars"], json!({"misses": 0.0, "solved": false}));

    assert_eq!(described(game.activated(true)), ["send Say the word"]);
    assert_eq!(described(game.handle(&message("  "))), [""; 0]);
    assert_eq!(
        described(game.handle(&message("tuna"))),
        ["send was 0", "send now 1 of 2"]
    );
    let mut game = load(&serde_json::to_value(&game).unwrap());
    assert_eq!(
        described(game.handle(&message(" SwordFish "))),
        [
            "react ✅",
            "active false",
            "reply  SwordFish  it is, after 1 misses"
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
            "setting 'answer': null is not text, a number or a yes/no value",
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
    assert_eq!(state["vars"]["misses"], 1.0);
}

#[test]
fn conditions_compare_values() {
    let text = |s: &str| json!({"value": s});
    let cases = [
        (text(" Ünder "), "equals", Some(text("üNDER")), true),
        (text("ab"), "equals", Some(text("a b")), false),
        (
            json!({"value": 2}),
            "equals",
            Some(json!({"value": 2.0})),
            true,
        ),
        (
            json!({"value": 3}),
            "more_than",
            Some(json!({"value": 2})),
            true,
        ),
        (
            json!({"value": 2}),
            "more_than",
            Some(json!({"value": 2})),
            false,
        ),
        (
            json!({"value": 1}),
            "less_than",
            Some(json!({"value": 2})),
            true,
        ),
        (text("The Cat sat"), "contains", Some(text(" cat ")), true),
        (text("cat"), "contains", Some(text("cats")), false),
        (text(" é "), "is_one_letter", None, true),
        (text("ab"), "is_one_letter", None, false),
        (text("1"), "is_one_letter", None, false),
        (json!({"value": true}), "is_yes", None, true),
        (json!({"value": false}), "is_yes", None, false),
        (text("  "), "is_empty", None, true),
        (text("a"), "is_empty", None, false),
    ];
    for (left, op, right, holds) in cases {
        for not in [false, true] {
            let mut condition = json!({"left": left, "op": op, "not": not});
            if let Some(right) = &right {
                condition["right"] = right.clone();
            }
            let rule = json!({
                "conditions": [condition],
                "actions": [{"type": "send", "text": "ran"}],
            });
            let mut game = place(game_with(json!([]), "message", rule), json!({})).unwrap();
            assert_eq!(
                !game.handle(&message("")).is_empty(),
                holds != not,
                "{condition}"
            );
        }
    }
}

#[test]
fn conditions_join_with_all_or_any() {
    let is = |yes: bool| json!({"left": {"value": yes}, "op": "is_yes"});
    for (join, conditions, runs) in [
        ("all", json!([is(true), is(false)]), false),
        ("all", json!([is(true), is(true)]), true),
        ("any", json!([is(false), is(true)]), true),
        ("any", json!([is(false), is(false)]), false),
        ("any", json!([]), true),
    ] {
        let rule = json!({
            "join": join,
            "conditions": conditions,
            "actions": [{"type": "turn_off"}],
        });
        let mut game = place(game_with(json!([]), "message", rule), json!({})).unwrap();
        assert_eq!(
            !game.handle(&message("")).is_empty(),
            runs,
            "{join} {conditions}"
        );
    }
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
            "turned_on",
            act(json!({"type": "react", "emoji": {"value": "✅"}})),
            "a reaction needs a player's message",
        ),
        (
            "turned_on",
            act(json!({"type": "send", "text": "hi", "reply": true})),
            "a reply needs a player's message",
        ),
        (
            "turned_off",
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
            "'last' is text, not a number",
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
            "turned_on" => "turned on",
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
            json!({"triggers": [{"on": "turned_on"}, {"on": "turned_on"}]}),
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
            json!({"type": "turn_off", "dealy": 5}),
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
