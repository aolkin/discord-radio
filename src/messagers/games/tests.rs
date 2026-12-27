mod hidden_message;
mod scripts;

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

fn described_action(action: &Action) -> String {
    match action {
        Action::Message(message) => format!("send {}", message.contents.content),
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
    let files = [
        "examples/games",
        "portal/preview/fixtures/games",
        "src/messagers/games/default_games",
    ]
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
