use super::*;
use crate::messagers::games::{GameDefinition, RunningGame, StoredValues};
use serde_json::{Value as Json, json};
use std::time::Instant;

fn script(code: &str) -> Json {
    json!({"script": {"code": code, "returns": "number"}})
}

fn named_results(code: &str) -> anyhow::Result<Json> {
    let game: GameDefinition = serde_json::from_value(json!({
        "name": "test",
        "vars": [{"name": "said", "type": {"list": "text"}}],
        "named": [
            {"name": "result", "formula": script(code)},
            {"name": "other", "formula": script("random(1, 9); loop {}")},
        ],
    }))?;
    game.check()?;
    let game = RunningGame::new(game, &StoredValues::default())?;
    Ok(serde_json::to_value(game)?["named_results"].take())
}

#[test]
fn an_action_script_runs_commands_and_gives_roles() {
    let mut game = hunt();
    let code = r#"command("advance", #{playlist: settings["prize"]}, 2);
        command("send_message", #{channel_id: settings["announce"], content: "{x}"});
        give_role(settings["solver role"], message.author);
        remove_role(settings["solver role"], message.author, 1);"#;
    game["settings"] = json!([
        {"name": "prize", "type": "playlist", "default": "lofi"},
        {"name": "announce", "type": "channel"},
        {"name": "solver role", "type": "role"},
    ]);
    game["vars"] = json!([]);
    game["triggers"] =
        json!([{"on": "message", "rules": [{"actions": [{"type": "script", "code": code}]}]}]);
    let mut game = place(game, json!({"announce": "7", "solver role": "8"})).unwrap();
    let ran = described(game.handle(&message("hi")));
    assert_eq!(ran.len(), 4, "{}", latest_error(&*game));
    assert!(
        ran[0].ends_with(", wait 2") && ran[1].contains("{x}"),
        "{ran:?}"
    );
    assert_eq!(ran[2..], ["give 8 to 2", "remove 8 from 2, wait 1"]);
}

#[test]
fn a_failed_action_script_undoes_its_rule() {
    for (code, problem) in [
        (
            r#"vars["count"] = "x""#,
            "'count': 'x' is not a number (line 2, position 5)",
        ),
        (
            r#"vars["winner"] = "2""#,
            "'winner': '2' is not a user (line 2, position 5)",
        ),
        (
            r#"vars["sign"] = "x""#,
            "'sign': 'x' is not a standard emoji (line 2, position 5)",
        ),
        (
            r#"react("x")"#,
            "react: 'emoji': 'x' is not a standard emoji (line 2, position 1)",
        ),
        (
            r#"give_role("1", message.author)"#,
            "give_role: 'role': '1' is not a role (line 2, position 1)",
        ),
        (
            r#"remove("siad", "a")"#,
            "remove: there is no var 'siad' (line 2, position 1)",
        ),
        (
            r#"start_timer(" ", 1)"#,
            "start_timer: 'timer' is empty (line 2, position 1)",
        ),
        (
            r#"message.text = "x""#,
            "No writable property 'text' - a setter is not registered for type 'message' to handle 'string' (line 2, position 9)",
        ),
        (
            r#"command("dance")"#,
            "command: there is no such command (line 2, position 1)",
        ),
        (
            r#"command("advance", #{song: 1})"#,
            "command: there is no field 'song' (line 2, position 1)",
        ),
        (
            "loop { deactivate(); }",
            "deactivate: a script can run at most 100 actions (line 2, position 8)",
        ),
        ("loop {}", "the script took too long (line 2, position 6)"),
    ] {
        let game = values_game(
            json!([]),
            json!({"actions": [
                {"type": "increase", "var": "count", "by": {"value": 1}},
                {"type": "send", "text": "before"},
                {"type": "script", "code": format!("send(\"a\"); vars[\"count\"] += 1;\n{code}")},
            ]}),
        );
        let mut game = place(game, json!({})).unwrap();
        assert_eq!(described(game.handle(&message(" hi "))), [""; 0], "{code}");
        assert_eq!(state(&*game)["vars"]["count"], 5.0);
        let expected =
            json!({"problem": format!("player's message, rule 1: {problem}"), "message": "hi"});
        assert_eq!(latest_error(&*game), expected, "{code}");
        assert_eq!(
            latest_error(&*load(&serde_json::to_value(&game).unwrap())),
            expected
        );
    }
}

#[test]
fn a_failed_condition_script_counts_as_false() {
    let named =
        json!([{"name": "broken", "formula": script(r#"vars["ready"].nope()"#, json!("yes_no"))}]);
    for condition in [
        json!({"script": "1"}),
        json!({"script": r#"vars["count"] = 9; true"#}),
        json!({"left": {"named": "broken"}, "op": "is_yes", "not": true}),
    ] {
        let mut game = values_game(
            named.clone(),
            json!({"conditions": [condition], "actions": [{"type": "deactivate"}]}),
        );
        game["triggers"][0]["rules"]
            .as_array_mut()
            .unwrap()
            .push(json!({"actions": [{"type": "send", "text": "second"}]}));
        let mut game = place(game, json!({})).unwrap();
        assert_eq!(described(game.handle(&message(""))), ["send second"]);
        let problem = latest_error(&*game)["problem"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(
            problem.starts_with("player's message, rule 1: "),
            "{problem}"
        );
    }
}

#[test]
fn a_script_reads_only_the_details_of_its_event() {
    let code = |code: &str| json!([{"actions": [{"type": "script", "code": code}]}]);
    let mut game = json!({
        "name": "test",
        "settings": [{"name": "limit", "type": "number"}],
        "triggers": [
            {"on": "settings_changed", "rules": code(r#"send(changed_setting + settings["limit"])"#)},
            {"on": "activated", "rules": code(r#"send("a", true)"#)},
            {"on": "deactivated", "rules": code(r#"react("✅")"#)},
        ],
    });
    let mut running = bound(game.clone(), json!({}));
    let ready = running.configure(json!({"limit": 3})).unwrap();
    assert_eq!(run(&mut running, ready), ["send limit3"]);
    for (active, expected) in [
        (
            true,
            "turned on, rule 1: send: a reply needs a player's message (line 1, position 1)",
        ),
        (
            false,
            "turned off, rule 1: react: a reaction needs a player's message (line 1, position 1)",
        ),
    ] {
        assert_eq!(turn(&mut running, active), [""; 0]);
        assert_eq!(
            latest_error(&*running.handler),
            json!({"problem": expected})
        );
    }

    for (script, expected) in [
        (
            json!({"type": "script", "code": "let a = 1;\nlet b = ;"}),
            "action 1: the script has an error: Unexpected ';' (line 2, position 9)",
        ),
        (
            json!({"type": "script", "code": " "}),
            "action 1: the script is empty",
        ),
        (
            json!({"type": "script", "code": "1;".repeat(6000)}),
            "action 1: the script has more than 10000 characters",
        ),
        (
            json!({"type": "script", "code": "eval(\"1\")"}),
            "action 1: the script has an error: reserved keyword 'eval' is disabled (line 1, position 1)",
        ),
        (
            json!({"type": "if", "condition": {"script": "1"}, "actions": [
                {"type": "deactivate"},
                {"type": "start_timer", "timer": "a", "seconds": script("1 +", json!("number"))},
            ]}),
            "action 1: action 2: the script has an error: Script is incomplete (line 1, position 4)",
        ),
        (
            json!({"type": "if", "condition": {"script": "("}}),
            "action 1: condition: the script has an error: Script is incomplete (line 1, position 2)",
        ),
        ("let l = [1]; loop { l += l; }", "too large"),
        (
            r#"let l = []; loop { l.push(vars); vars["said"]; }"#,
            "too large",
        ),
        (
            "let l = [1]; l.pad(4611686018427387904, l);",
            "can only be padded",
        ),
        ("[[1]]", "a list cannot hold a list"),
        ("fn f(n) { f(n + 1) } f(0)", "Stack overflow"),
        (r#"Fn("sleep").call(100)"#, "cannot sleep"),
        (&format!("parse_json(\"{}\")", deep(4000)), "complex"),
    ] {
        game["triggers"] = json!([{"on": "activated", "rules": [{"actions": [script]}]}]);
        assert_eq!(
            problem(place(game.clone(), json!({}))),
            format!("turned on, rule 1: {expected}")
        );
    }

    game["triggers"] = json!([{"on": "activated", "rules": [
        {"conditions": [{"script": "true"}, {"script": "let"}]},
    ]}]);
    assert_eq!(
        problem(place(game, json!({}))),
        "turned on, rule 1: condition 2: the script has an error: Expecting name of a variable (line 1, position 4)"
    );
}

#[test]
fn hostile_scripts_end_soon() {
    let deep =
        |open: &str, close: &str, count| format!("{}1{}", open.repeat(count), close.repeat(count));
    for (code, expected) in [
        ("loop {}".to_string(), "took too long"),
        ("while true { try { loop {} } catch {} }".to_string(), "took too long"),
        (r#"let s = "ab"; loop { s += s; }"#.to_string(), "too large"),
        (r#"let s = "ab"; s.pad(15000, "c"); s.replace("", s);"#.to_string(), "more than 20000 bytes"),
        (r#"let s = "ab"; s.pad(9, "");"#.to_string(), "the padding is empty"),
        ("let l = [1]; loop { l += l; }".to_string(), "too large"),
        ("let l = [1]; loop { l.push(l); }".to_string(), "too large"),
        ("let l = [1, 2, 3]; l.pad(4611686018427387904, l);".to_string(), "can only be padded"),
        ("let m = #{}; let n = 0; loop { m[`${n}`] = m; n += 1; }".to_string(), "t"),
        ("let l = []; loop { l.push(vars); vars[\"said\"]; }".to_string(), "too large"),
        ("fn f(n) { f(n + 1) } f(0)".to_string(), "Stack overflow"),
        ("let l = []; l.pad(5000, 1); l.sort(|a, b| random(-1, 1)); loop { l.sort(|a, b| random(-1, 1)); }".to_string(), "t"),
        ("Fn(\"sleep\").call(100)".to_string(), "cannot sleep"),
        (format!("parse_json(\"{}\")", deep("[", "]", 4000)), "complex"),
        (r#"named["result"]"#.to_string(), "more than 3 scripts read each other"),
        (r#"loop { named["other"]; }"#.to_string(), "took too long"),
    ] {
        let named = json!([
            {"name": "result", "formula": script(&code, json!("number"))},
            {"name": "other", "formula": script("random(1, 9); loop {}", json!("number"))},
        ]);
        let start = Instant::now();
        let game = place(values_game(named, json!({})), json!({})).unwrap();
        let state = state(&*game);
        let Some(problem) = state["named_results"]["result"]["problem"].as_str() else {
            panic!("{code} has a value");
        };
        assert!(problem.contains(expected), "{code}: {problem}");
        assert!(start.elapsed() < MAX_RUNNING_TIME * 10, "{code}");
    }
    let refused = named_results(&deep(900)).unwrap_err();
    assert!(format!("{refused:#}").contains("exceeds"));
}

#[test]
fn a_crash_ends_only_the_script() {
    let crash = catch_crash(|| {
        catch_crash(|| panic!("inner")).unwrap_err();
        assert!(is_running());
        panic!("outer")
    });
    assert_eq!(crash.unwrap_err().to_string(), "the script crashed");
    assert!(!is_running());
}
