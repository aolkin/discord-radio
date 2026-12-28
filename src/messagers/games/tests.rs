use super::definition::GameDefinition;
use super::running_game::RunningGame;
use crate::messagers::{Action, IncomingMessage, Messager, RepliedTo, Response};
use serde_json::{Value as Json, json};
use serenity::model::id::{MessageId, UserId};
use std::sync::Arc;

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
}

#[test]
fn a_game_is_saved_as_it_was_read_and_refuses_unknown_fields() {
    let saved = concat!(
        r#"{"name":"test","settings":[{"name":"word","type":"text"}],"#,
        r#""vars":[{"name":"misses","type":"number"}],"#,
        r#""named":[{"name":"today","formula":"now"}],"#,
        r#""triggers":[{"on":"message","rules":[]}]}"#,
    );
    let game: GameDefinition = serde_json::from_str(saved).unwrap();
    assert_eq!(serde_json::to_string(&game).unwrap(), saved);
    let misspelled = saved.replace("vars", "varz");
    let refused = serde_json::from_str::<GameDefinition>(&misspelled).unwrap_err();
    assert!(refused.to_string().contains("unknown field `varz`"));
    let shared = json!([{"name": "misses", "type": "number", "shared": true}]);
    let refused = place(game_with(shared, "message", json!({})), json!({})).unwrap_err();
    assert!(refused.to_string().contains("only a dialogue"));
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

#[test]
fn an_edited_game_keeps_what_its_running_games_still_declare() {
    let shown =
        json!({"on": "activated", "rules": [{"actions": [{"type": "send", "text": "{word}"}]}]});
    let guessed = json!({"on": "message", "rules": [{"actions": [
        {"type": "increase", "var": "misses", "by": {"value": 1}},
        {"type": "increase", "var": "retyped var", "by": {"value": 1}},
    ]}]});
    let old = json!({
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
        "triggers": [&shown, guessed],
    });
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
        "triggers": [shown],
    });

    let settings = json!({"word": "eel", "retyped": "z", "gone": 3, "more options": "b", "fewer options": "b"});
    let mut game = place(old, settings).unwrap();
    game.handle(&message("guess"));
    let new: Arc<GameDefinition> = Arc::new(serde_json::from_value(new).unwrap());
    new.check().unwrap();
    game.update_game(Arc::clone(&new)).unwrap();
    game.update_game(new).unwrap();
    let mut game = load(&serde_json::to_value(&game).unwrap());

    let state = state(&*game);
    assert_eq!(
        state["settings"],
        json!({"word": "eel", "retyped": 4.0, "more options": "b", "fewer options": "c", "added": 9.0, "room": null})
    );
    assert_eq!(
        state["vars"],
        json!({"misses": 1.0, "retyped var": ["x"], "added var": "hi"})
    );
    assert_eq!(described(game.activated(true)), ["send eel"]);
}
