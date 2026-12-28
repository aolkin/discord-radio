use super::*;
use crate::bot_command::{ActivateMessagerRequest, BotCommand};
use crate::messagers::games::RunningGame;
use crate::persistence::FileStore;
use serde_json::{Value as Json, json};

const GUILD: GuildId = GuildId::new(1);
const ROOM: ChannelId = ChannelId::new(2);

async fn bot_state(dir: &tempfile::TempDir) -> Data {
    let folder = dir.path().to_path_buf();
    let files = FileResolver::new(folder.to_string_lossy().to_string(), None);
    let store = Arc::new(FileStore::new(folder));
    let songbird = Songbird::serenity();
    Box::leak(Box::new(
        BotState::new(files, store, UserId::new(1), songbird).await,
    ))
}

fn add(
    data: Data,
    name: &str,
    game: Json,
    settings: Json,
    active: bool,
) -> watch::Receiver<MessagerStatus> {
    let game = serde_json::from_value(game).unwrap();
    let settings = serde_json::from_value(settings).unwrap();
    let handler = Box::new(RunningGame::new(game, &settings).unwrap());
    data.add_messager(GUILD, ROOM, name.to_string(), handler, active)
        .unwrap()
        .unwrap();
    data.messagers.lock().unwrap()[&ROOM][name].status.clone()
}

#[tokio::test]
async fn commands_activate_and_deactivate_only_the_games_of_their_server() {
    let dir = tempfile::tempdir().unwrap();
    let data = bot_state(&dir).await;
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
    let switcher = json!({
        "name": "switcher",
        "settings": [{"name": "room", "type": "channel"}],
        "triggers": [{"on": "triggered", "trigger": "switch", "rules": [{"actions": [
            {"type": "command", "command": "activate_messager", "fields": {
                "channel_id": {"setting": "room"},
                "name": {"value": "counter"},
                "active": {"value": false},
            }},
        ]}]}],
    });
    let mut status = add(data, "counter", counter, json!({}), false);
    add(data, "switcher", switcher, json!({"room": "2"}), true);
    let activate = |guild_id: u64, name: &str, active: bool| {
        let command = BotCommand::ActivateMessager(ActivateMessagerRequest {
            channel_id: ROOM,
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
    let command = MessagerCommand::Trigger("switch".to_string());
    data.send_messager_command(
        MessagerSelection {
            guild_id: Some(GUILD),
            channel_id: Some(ROOM),
            name: Some("switcher".to_string()),
        },
        command,
    )
    .unwrap();
    let deactivated = tokio::time::timeout(wait, status.wait_for(|status| !status.active));
    assert_eq!(
        deactivated.await.unwrap().unwrap().state["vars"],
        json!({"activations": 1.0, "deactivations": 1.0})
    );
}
