use super::definition::GameDefinition;
use super::running_game::RunningGame;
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
fn a_game_plays_through_and_survives_a_restart() {
    let mut game = place(lock(), json!({"answer": "tuna"})).unwrap();
    assert_eq!(described(game.activated(true)), ["send Say the word"]);
    assert_eq!(described(game.handle(&message("cod"))), ["send 1 of 2"]);
    let mut game = load(&serde_json::to_value(&game).unwrap());
    assert_eq!(
        described(game.handle(&message(" Tuna "))),
        ["active false", "send Right after 1"]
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
        (json!({"value": true}), "is_no", None, false),
        (json!({"value": false}), "is_no", None, true),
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
            "actions": [{"type": "deactivate"}],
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
