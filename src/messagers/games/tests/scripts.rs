use super::*;
use crate::messagers::games::script_engine::{MAX_RUNNING_TIME, catch_crash, is_running};
use std::time::Instant;

fn script(code: &str) -> Json {
    json!({"script": {"code": code, "returns": "number"}})
}

fn named_game(code: &str) -> Json {
    json!({
        "name": "test",
        "vars": [{"name": "said", "type": {"list": "text"}}],
        "named": [
            {"name": "result", "formula": script(code)},
            {"name": "other", "formula": script("random(1, 9); loop {}")},
        ],
    })
}

#[test]
fn hostile_scripts_end_soon() {
    let deep = |count| format!("{}1{}", "[".repeat(count), "]".repeat(count));
    for (code, expected) in [
        ("loop {}", "took too long"),
        ("while true { try { loop {} } catch {} }", "took too long"),
        (r#"loop { named["other"]; }"#, "took too long"),
        (r#"named["result"]"#, "more than 3 scripts read each other"),
        (r#"let s = "ab"; loop { s += s; }"#, "too large"),
        (
            r#"let s = "ab"; s.pad(15000, "c"); s.replace("", s);"#,
            "more than 20000 bytes",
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
        let start = Instant::now();
        let game = place(named_game(code), json!({})).unwrap();
        let state = state(&*game);
        let Some(problem) = state["named_results"]["result"]["problem"].as_str() else {
            panic!("{code} has a value");
        };
        assert!(problem.contains(expected), "{code}: {problem}");
        assert!(start.elapsed() < MAX_RUNNING_TIME * 10, "{code}");
    }
    let refused = place(named_game(&deep(900)), json!({})).unwrap_err();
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
