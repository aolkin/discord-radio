use super::*;
use crate::bucket::registry::RegistryEntry as _;

const SOLVER_ROLE: &str = "5";

fn placed(settings: Json) -> MessagerBinding {
    let game = serde_json::from_str(GameDefinition::DEFAULTS[0]).unwrap();
    let mut all = json!({"message": "Hi, Ho 2", "solver role": SOLVER_ROLE});
    all.as_object_mut()
        .unwrap()
        .extend(settings.as_object().unwrap().clone());
    bound(game, all)
}

#[test]
fn hidden_message_plays_through() {
    let mut game = placed(json!({"cooldown": 60, "prize playlist": "victory"}));
    assert_eq!(turn(&mut game, true), ["send ⬛⬛, ⬛⬛ 2"]);
    for ignored in ["", "hi", "2", "!"] {
        assert_eq!(say(&mut game, ignored), [""; 0], "{ignored}");
    }
    assert_eq!(say(&mut game, " h "), ["react ✅", "send H⬛, H⬛ 2"]);

    let waiting = say(&mut game, "x");
    let [clock] = waiting.as_slice() else {
        panic!("{waiting:?} is not one countdown");
    };
    assert!(clock.starts_with("countdown 59.") && clock.ends_with(" of 60"));
    let cooled_down = |game: &mut MessagerBinding| {
        let mut saved = serde_json::to_value(&*game).unwrap();
        saved["handler"]["vars"]["last guess time"] = json!("2020-01-01T00:00:00Z");
        *game = serde_json::from_value(saved).unwrap();
    };
    for (guess, reaction, board) in [
        ("H", "🔁", "H⬛, H⬛ 2"),
        ("z", "❌", "H⬛, H⬛ 2"),
        ("I", "✅", "Hi, H⬛ 2"),
    ] {
        cooled_down(&mut game);
        assert_eq!(
            say(&mut game, guess),
            [format!("react {reaction}"), format!("send {board}")]
        );
    }
    cooled_down(&mut game);
    assert_eq!(
        say(&mut game, "o"),
        [
            "react ✅",
            "send Hi, Ho 2",
            "advance to playlist \"victory\"",
            "give 5 to 2",
            "send <@2> solved it after 5 guesses!",
        ]
    );
    assert!(!game.active);

    assert_eq!(turn(&mut game, true), ["send Hi, Ho 2"]);
    assert_eq!(say(&mut game, "h"), [""; 0]);
}

#[test]
fn hidden_message_starts_over_only_for_a_new_message() {
    let mut game = placed(json!({"message": "A 1"}));
    let edit = |game: &mut MessagerBinding, settings: Json| {
        let ready = game.configure(settings).unwrap();
        run(game, ready)
    };
    turn(&mut game, true);
    say(&mut game, "z");
    let mut settings = json!({"message": "A 1", "hidden symbol": "□", "solver role": SOLVER_ROLE});
    assert_eq!(edit(&mut game, settings.clone()), [""; 0]);
    assert_eq!(say(&mut game, "Z"), ["react 🔁", "send □ 1"]);

    settings["message"] = json!("zoo 1");
    assert_eq!(edit(&mut game, settings), ["send New puzzle! □□□ 1"]);
    assert_eq!(say(&mut game, "o"), ["react ✅", "send □oo 1"]);
    assert_eq!(
        say(&mut game, "z"),
        [
            "react ✅",
            "send zoo 1",
            "give 5 to 2",
            "send <@2> solved it after 4 guesses!",
        ]
    );
}
