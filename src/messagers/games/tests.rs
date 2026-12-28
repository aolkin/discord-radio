use super::definition::GameDefinition;
use super::running_game::RunningGame;
use crate::bot_command::{ActivateMessagerRequest, BotCommand};
use crate::bucket::FileResolver;
use crate::messagers::{Action, IncomingMessage, Messager, RepliedTo, Response};
use crate::persistence::FileStore;
use crate::state::{BotState, Data};
use serde_json::{Value as Json, json};
use serenity::model::id::{ChannelId, GuildId, MessageId, UserId};
use std::sync::Arc;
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
async fn commands_activate_and_deactivate_only_the_games_of_their_server() {
    let dir = tempfile::tempdir().unwrap();
    let data = bot_state(&dir).await;
    let (guild, room) = (GuildId::new(1), ChannelId::new(2));
    let count =
        |var: &str| json!({"actions": [{"type": "increase", "var": var, "by": {"value": 1}}]});
    let counter = json!({
        "name": "counter",
        "vars": [{"name": "activations", "type": "number"}, {"name": "deactivations", "type": "number"}],
        "triggers": [
            {"on": "activated", "rules": [count("activations")]},
            {"on": "deactivated", "rules": [count("deactivations")]},
        ],
    });
    let mut switcher = game_with(
        json!([]),
        "message",
        json!({"actions": [{"type": "command", "command": "activate_messager", "fields": {
            "channel_id": {"setting": "room"},
            "name": {"value": "counter"},
            "active": {"value": false},
        }}]}),
    );
    switcher["settings"] = json!([{"name": "room", "type": "channel"}]);
    let add = |name: &str, game: Json, settings: Json, active: bool| {
        let handler = place(game, settings).unwrap();
        data.add_messager(guild, room, name.to_string(), handler, active)
            .unwrap()
            .unwrap();
    };
    add("counter", counter, json!({}), false);
    add("switcher", switcher, json!({"room": "2"}), true);
    let mut status = data.messagers.lock().unwrap()[&room]["counter"]
        .status
        .clone();
    let activate = |guild_id: u64, name: &str, active: bool| {
        let command = BotCommand::ActivateMessager(ActivateMessagerRequest {
            channel_id: room,
            name: name.to_string(),
            active,
        });
        async move { command.run(data, GuildId::new(guild_id)).await }
    };

    activate(1, "counter", true).await.unwrap();
    activate(1, "counter", true).await.unwrap();
    for (guild_id, name) in [(9, "counter"), (1, "Counter")] {
        assert!(activate(guild_id, name, false).await.is_err());
    }
    let wait = Duration::from_secs(5);
    let activated = tokio::time::timeout(wait, status.wait_for(|status| status.active));
    assert_eq!(
        activated.await.unwrap().unwrap().state["vars"]["deactivations"],
        0.0
    );
    data.send_to_messagers(room, message("go")).unwrap();
    let deactivated = tokio::time::timeout(wait, status.wait_for(|status| !status.active));
    assert_eq!(
        deactivated.await.unwrap().unwrap().state["vars"],
        json!({"activations": 1.0, "deactivations": 1.0})
    );
}
