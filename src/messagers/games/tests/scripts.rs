use super::*;
use crate::messagers::games::script::{MAX_RUNNING_TIME, catch_crash, is_running};
use std::time::Instant;

const BOARD: &str = r#"let mode = settings["hidden characters"];
let out = "";
for c in settings["message"].chars() {
  let hidable = if mode == "letters" { c.is_alphabetic() } else if mode == "letters and digits" { c.is_alphanumeric() } else { !c.is_whitespace() };
  out += if hidable && !vars["guessed"].contains(c.to_lower()) { settings["hidden symbol"] } else { c };
}
out"#;

fn script(code: &str, returns: Json) -> Json {
    json!({"script": {"code": code, "returns": returns}})
}

fn board_game(message: &str, rules: Json) -> Json {
    json!({
        "name": "board",
        "settings": [
            {"name": "message", "type": "text", "default": message},
            {"name": "hidden characters", "type": {"choice": ["letters", "letters and digits", "all"]}},
            {"name": "hidden symbol", "type": "text", "default": "□"},
        ],
        "vars": [{"name": "guessed", "type": {"list": "text"}}],
        "named": [
            {"name": "guess", "formula": formula("lower", &[json!({"message": "text"})])},
            {"name": "board", "formula": script(BOARD, json!("text"))},
            {"name": "solved", "formula": formula("equals", &[json!({"named": "board"}), json!({"setting": "message"})])},
        ],
        "triggers": [{"on": "message", "rules": rules}],
    })
}

/// A game with a value of each kind and one rule under the player's message.
fn values_game(named: Json, rule: Json) -> Json {
    json!({
        "name": "values",
        "settings": [
            {"name": "limit", "type": "number", "default": 5},
            {"name": "words", "type": {"list": "text"}, "default": ["red", "blue"]},
        ],
        "vars": [
            {"name": "count", "type": "number", "initial": 5},
            {"name": "ready", "type": "yes_no"},
            {"name": "said", "type": {"list": "text"}},
            {"name": "last", "type": "time"},
            {"name": "winner", "type": "user"},
            {"name": "helpers", "type": {"list": "user"}},
            {"name": "sign", "type": "emoji"},
            {"name": "song", "type": "playlist"},
        ],
        "named": named,
        "triggers": [{"on": "message", "rules": [rule]}],
    })
}

fn acting(code: &str) -> Json {
    values_game(
        json!([]),
        json!({"actions": [{"type": "script", "code": code}]}),
    )
}

fn latest_error(game: &dyn Messager) -> Json {
    state(game)["latest_error"].clone()
}

#[test]
fn the_board_and_the_sample_scripts_run() {
    let sample = r#"message.text.to_lower().contains(settings["message"].to_lower())"#;
    let act = "vars[\"guessed\"].push(named[\"guess\"]);\nsend(named[\"board\"]);";
    let count = script(r#"vars["guessed"].len()"#, json!("number"));
    let mut game = place(
        board_game(
            "Hi 2 you",
            json!([
                {"conditions": [{"script": sample}], "actions": [{"type": "send", "text": "said it"}]},
                {"actions": [
                    {"type": "script", "code": act},
                    {"type": "send", "text": "{solved}", "delay": count},
                ]},
            ]),
        ),
        json!({}),
    )
    .unwrap();
    assert_eq!(
        described(game.handle(&message("H"))),
        ["send H□ 2 □□□", "send no, wait 1"]
    );
    assert_eq!(
        described(game.handle(&message("oh, hi 2 YOU"))),
        ["send said it"]
    );
    assert_eq!(
        game.named_results()["board"],
        NamedResult::Value(json!("H□ 2 □□□"))
    );
}

/// What the code gives as a named value of the type, or why it gives nothing.
fn result(code: &str, returns: Json) -> NamedResult {
    let named = json!([{"name": "result", "formula": script(code, returns)}]);
    let game = place(values_game(named, json!({})), json!({})).unwrap();
    game.named_results()["result"].clone()
}

#[test]
fn a_formula_script_gives_a_value_of_its_type() {
    for (code, returns, expected) in [
        (
            r#"settings["limit"] - vars["count"] / 2"#,
            json!("number"),
            json!(2.5),
        ),
        (
            r#"let half = vars["count"]; half /= 2; half"#,
            json!("number"),
            json!(2.5),
        ),
        (
            r#"settings["words"][vars["count"] / 5]"#,
            json!("text"),
            json!("blue"),
        ),
        (
            r#"settings["words"].filter(|w| w != "red")"#,
            json!({"list": "text"}),
            json!(["blue"]),
        ),
        (r#"["a", 'b', 3].join("-")"#, json!("text"), json!("a-b-3")),
        (
            r#"let t = "abc"; t.replace("b", "xx"); t"#,
            json!("text"),
            json!("axxc"),
        ),
        (
            r#"let t = "a"; t.pad(4, "bc"); t"#,
            json!("text"),
            json!("abcb"),
        ),
        (
            r#"let l = [1]; l.pad(3, 0); l"#,
            json!({"list": "number"}),
            json!([1.0, 0.0, 0.0]),
        ),
        ("('a'.to_int() + 1).to_char()", json!("text"), json!("b")),
        (
            "let n = random(2, 4); n >= 2 && n <= 4",
            json!("yes_no"),
            json!(true),
        ),
        (
            r#"vars["last"].is_empty() && vars["winner"].is_empty()"#,
            json!("yes_no"),
            json!(true),
        ),
        (
            r#"settings["limit"] - seconds_since(vars["last"]) < 0"#,
            json!("yes_no"),
            json!(true),
        ),
        ("seconds_since(now())", json!("number"), json!(0.0)),
        (
            r#"vars["winner"] == vars["helpers"]"#,
            json!("yes_no"),
            json!(false),
        ),
        (r#"vars["winner"]"#, json!("user"), json!(null)),
        (r#""✅""#, json!("emoji"), json!("✅")),
        (r#""lofi""#, json!("playlist"), json!("lofi")),
        (r#""""#, json!("playlist"), json!(null)),
    ] {
        assert_eq!(
            result(code, returns),
            NamedResult::Value(expected),
            "{code}"
        );
    }
    for (code, returns, expected) in [
        (
            r#""red""#,
            "number",
            "the script's result: 'red' is not a number",
        ),
        (
            r#""123""#,
            "user",
            "the script's result: '123' is not a user",
        ),
        (
            r#""red""#,
            "emoji",
            "the script's result: 'red' is not a standard emoji",
        ),
        (
            "let x = 1;",
            "number",
            "the script's result: there is no value",
        ),
        (
            "#{a: 1}",
            "text",
            "the script's result: map is not a game value",
        ),
        (
            "0.0 / 1 - 1 / 0.0",
            "number",
            "a number is divided by zero (line 1, position 13)",
        ),
        (
            "let a = 1;\nvars[\"cuont\"]",
            "number",
            "there is no var 'cuont' (line 2, position 5)",
        ),
        (
            r#"vars["limit"]"#,
            "number",
            "there is no var 'limit' (line 1, position 5)",
        ),
        (
            r#"vars["count"] = 1"#,
            "number",
            "only an action can change 'count' (line 1, position 5)",
        ),
        (
            r#"vars["said"].push("a"); 1"#,
            "number",
            "only an action can change 'said' (line 1, position 5)",
        ),
        (
            r#"settings["words"].push("a"); 1"#,
            "number",
            "'words' is not a var, so a script cannot change it (line 1, position 9)",
        ),
        (
            "message.text",
            "text",
            "'message text' needs a player's message (line 1, position 9)",
        ),
        (
            "changed_setting",
            "text",
            "Variable not found: changed_setting (line 1, position 1)",
        ),
        (
            r#"send("a")"#,
            "text",
            "Function not found: send (&str | ImmutableString | String) (line 1, position 1)",
        ),
        (
            "sleep(1)",
            "number",
            "a script cannot sleep (line 1, position 1)",
        ),
    ] {
        assert_eq!(
            result(code, json!(returns)),
            NamedResult::Problem(expected.to_string()),
            "{code}"
        );
    }
}

#[test]
fn an_action_script_changes_vars_and_runs_actions() {
    for (code, actions, vars) in [
        (
            r#"vars["said"].push(message.text); vars["count"] += 1; send("n" + vars["count"]);"#,
            json!(["send n6"]),
            json!({"said": ["hi {count}"], "count": 6.0}),
        ),
        (
            r#"vars["said"] = ["a", "b"]; vars["said"][0] = "c"; add("said", "B"); add("said", "d"); remove("said", "b");"#,
            json!([]),
            json!({"said": ["c", "d"]}),
        ),
        (
            r#"set("ready", true); increase("count", 2.5); reset("said"); vars["song"] = "lofi"; vars["last"] = now();"#,
            json!([]),
            json!({"ready": true, "count": 7.5, "said": [], "song": "lofi"}),
        ),
        (
            r#"send(message.text); send("a", true); send(`${message.author}: ${[message.author]}`, false, 3);"#,
            json!(["send hi {count}", "reply a", "send <@2>: [<@2>], wait 3"]),
            json!({}),
        ),
        (
            r#"react("✅"); react("❌", 1); unreact("✅", 2); countdown(4, 5); countdown(4, 5, 6);"#,
            json!([
                "react ✅",
                "react ❌, wait 1",
                "unreact ✅, wait 2",
                "countdown 4 of 5",
                "countdown 4 of 5, wait 6"
            ]),
            json!({}),
        ),
        (
            r#"start_timer("hint", 60); cancel_timer("hint"); deactivate();"#,
            json!(["start hint, 60", "cancel hint", "active false"]),
            json!({}),
        ),
        (
            r#"vars["winner"] = message.author; vars["helpers"].push(vars["winner"]);
               if message.author == vars["winner"] && !message.replies_to_bot && message.mentions.is_empty() { send("won"); }"#,
            json!(["send won"]),
            json!({"winner": "2", "helpers": ["2"]}),
        ),
        (
            r#"try { vars["count"] = "x"; } catch { send("caught"); }"#,
            json!(["send caught"]),
            json!({"count": 5.0}),
        ),
    ] {
        let mut game = place(acting(code), json!({})).unwrap();
        assert_eq!(
            json!(described(game.handle(&message("hi {count}")))),
            actions,
            "{code}"
        );
        let found = state(&*game);
        for (name, value) in vars.as_object().unwrap() {
            assert_eq!(found["vars"][name], *value, "{code}: {name}");
        }
        assert_eq!(found["latest_error"], json!(null), "{code}");
    }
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
            "the script has an error: Unexpected ';' (line 2, position 9)",
        ),
        (
            json!({"type": "script", "code": " "}),
            "the script is empty",
        ),
        (
            json!({"type": "script", "code": "1;".repeat(6000)}),
            "the script has more than 10000 characters",
        ),
        (
            json!({"type": "script", "code": "eval(\"1\")"}),
            "the script has an error: reserved keyword 'eval' is disabled (line 1, position 1)",
        ),
        (
            json!({"type": "if", "condition": {"script": "("}}),
            "the script has an error: Script is incomplete (line 1, position 2)",
        ),
        (
            json!({"type": "start_timer", "timer": "a", "seconds": script("\"a\"", json!("text"))}),
            "the script is text, not a number",
        ),
        (
            json!({"type": "start_timer", "timer": "a", "seconds": script("1", json!({"choice": ["a"]}))}),
            "a choice can only be a setting",
        ),
    ] {
        game["triggers"] = json!([{"on": "activated", "rules": [{"actions": [script]}]}]);
        assert_eq!(
            problem(place(game.clone(), json!({}))),
            format!("turned on, rule 1: {expected}")
        );
    }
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
        let game = place(values_game(named, json!({})), json!({})).unwrap();
        let start = Instant::now();
        let results = game.named_results();
        let NamedResult::Problem(problem) = &results["result"] else {
            panic!("{code} has a value");
        };
        assert!(problem.contains(expected), "{code}: {problem}");
        assert!(start.elapsed() < MAX_RUNNING_TIME * 10, "{code} took {:?}", start.elapsed());
    }
    for (open, close) in [
        ("(", ")"),
        ("[", "]"),
        ("{", "}"),
        ("- ", ""),
        ("if a {", "}"),
    ] {
        let found = place(acting(&deep(open, close, 900)), json!({}));
        let found = problem(found);
        assert!(found.contains("exceeds"), "{open}: {found}");
    }
}

#[test]
fn a_script_after_the_time_limit_does_not_start() {
    let named = json!([
        {"name": "endless", "formula": script("loop {}", json!("number"))},
        {"name": "next", "formula": script("1", json!("number"))},
    ]);
    let game = place(values_game(named, json!({})), json!({})).unwrap();
    assert_eq!(
        game.named_results()["next"],
        NamedResult::Problem("the scripts took too long".to_string())
    );
}

#[test]
fn a_crash_ends_only_the_script() {
    let crash = catch_crash(|| {
        catch_crash(|| panic!("inner")).unwrap_err();
        assert!(is_running());
        panic!("outer")
    });
    assert_eq!(problem(crash), "the script crashed");
    assert!(!is_running());
}

/// Each script waits deep inside its functions for the next, between long formulas.
#[test]
fn nested_scripts_fit_in_a_thread() {
    let named: Vec<Json> = (0..3)
        .map(|index| {
            let next = match index {
                0 => "1".to_string(),
                _ => format!("g[\"n{}\"]", index - 1),
            };
            let code = format!(
                "fn same(x) {{ x }}
                fn f(g, n) {{ if n == 0 {{ return same(same(same({next}))); }} same(same(same(f(g, n - 1)))) }}
                f(named, 4)"
            );
            let mut slot = script(&code, json!("number"));
            for _ in 0..29 {
                slot = formula("plus", &[json!({"value": 1}), slot]);
            }
            json!({"name": format!("n{index}"), "formula": slot})
        })
        .collect();
    let game = place(values_game(json!(named), json!({})), json!({})).unwrap();
    assert_eq!(game.named_results()["n2"], NamedResult::Value(json!(88.0)));
}
