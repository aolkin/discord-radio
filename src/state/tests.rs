use super::*;
use crate::messagers::dialogues::RunningDialogue;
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
async fn a_saved_game_reaches_its_running_games_without_losing_a_guess() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("games")).unwrap();
    let counter = |name: &str, var: &str| {
        let count = |var: &str| json!({"type": "increase", "var": var, "by": {"value": 1}});
        json!({
            "name": name,
            "vars": [{"name": "guesses", "type": "number"}, {"name": var, "type": "number"}],
            "triggers": [{"on": "triggered", "trigger": "guess", "rules": [
                {"actions": [count("guesses"), count(var)]},
            ]}],
        })
    };
    let save = |game: Json| {
        let file = format!("games/{}.json", game["name"].as_str().unwrap());
        std::fs::write(dir.path().join(file), game.to_string()).unwrap();
    };
    save(counter("saved", "before"));
    let data = bot_state(&dir).await;
    let games = [
        ("one", "saved", "before", "after"),
        ("two", "saved", "before", "after"),
        ("alone", "not saved", "placed", "placed"),
    ];
    for (title, name, before, _) in games {
        let mut status = add(data, title, counter(name, "placed"), json!({}), true);
        let started = status.wait_for(|status| status.state != Json::Null);
        let started = tokio::time::timeout(Duration::from_secs(5), started).await;
        let vars = &started.unwrap().unwrap().state["vars"];
        assert_eq!(*vars, json!({"guesses": 0.0, before: 0.0}));
    }
    let guess = || {
        let command = MessagerCommand::Trigger("guess".to_string());
        data.send_messager_command(MessagerSelection::default(), command)
            .unwrap();
    };
    let reaches = async |title: &str, guesses: f64, var: &str| {
        let mut status = data.messagers.lock().unwrap()[&ROOM][title].status.clone();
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
}

#[tokio::test]
async fn a_stopped_messager_keeps_no_command_from_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let data = bot_state(&dir).await;
    let counter = json!({
        "name": "counter",
        "vars": [{"name": "count", "type": "number"}],
        "triggers": [{"on": "triggered", "trigger": "count", "rules": [
            {"actions": [{"type": "increase", "var": "count", "by": {"value": 1}}]},
        ]}],
    });
    let titles = ["one", "two", "three", "stopped"];
    let [one, two, three, _] =
        titles.map(|title| add(data, title, counter.clone(), json!({}), true));
    let stopped = {
        let runner = &data.messagers.lock().unwrap()[&ROOM]["stopped"];
        runner.task.abort();
        runner.commands.clone()
    };
    stopped.closed().await;

    let command = MessagerCommand::Trigger("count".to_string());
    data.send_messager_command(MessagerSelection::default(), command)
        .unwrap_err();
    for mut status in [one, two, three] {
        let counted = status.wait_for(|status| status.state["vars"]["count"] == 1.0);
        let counted = tokio::time::timeout(Duration::from_secs(5), counted).await;
        counted.unwrap().unwrap();
    }
}

#[tokio::test]
async fn a_saved_dialogue_reaches_its_running_ones_beside_a_game_of_the_same_name() {
    let dir = tempfile::tempdir().unwrap();
    let save = |folder: &str, saved: Json| {
        std::fs::create_dir_all(dir.path().join(folder)).unwrap();
        let file = dir.path().join(folder).join("saved.json");
        std::fs::write(file, saved.to_string()).unwrap();
    };
    let dialogue = |intro: &str| json!({"name": "saved", "intro": intro, "steps": [{"id": "only", "text": "Hi"}]});
    save("games", json!({"name": "saved", "triggers": []}));
    save("dialogues", dialogue("before"));
    let data = bot_state(&dir).await;
    let placed = RunningDialogue::new(
        serde_json::from_value(dialogue("placed")).unwrap(),
        &serde_json::from_value(json!({"mode": "shared"})).unwrap(),
    );
    let placed = Box::new(placed.unwrap());
    data.add_messager(GUILD, ROOM, "talk".to_string(), placed, false)
        .unwrap()
        .unwrap();
    let mut status = data.messagers.lock().unwrap()[&ROOM]["talk"].status.clone();
    let mut has_intro = async |intro: &str| {
        let reached = status.wait_for(|status| status.state["definition"]["intro"] == intro);
        let reached = tokio::time::timeout(Duration::from_secs(5), reached).await;
        reached.unwrap().unwrap();
    };
    has_intro("before").await;
    save("dialogues", dialogue("after"));
    data.games.reload().await;
    assert!(data.games.get("saved").is_some());
    has_intro("before").await;
    data.dialogues.reload().await;
    has_intro("after").await;
}
