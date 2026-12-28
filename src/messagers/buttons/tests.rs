use super::{Button, button_rows, text_box};
use poise::serenity_prelude::ActionRow;

fn button(id: &str, label: &str, asks_text: bool) -> Button {
    Button {
        id: id.to_string(),
        label: label.to_string(),
        asks_text,
    }
}

#[test]
fn buttons_go_in_rows_of_five_with_labels_that_fit() {
    let rows = button_rows(&vec![button("a", &"é".repeat(90), false); 6]);
    let rows = serde_json::to_value(rows).unwrap();
    assert_eq!(rows[0]["components"].as_array().unwrap().len(), 5);
    assert_eq!(rows[1]["components"].as_array().unwrap().len(), 1);
    assert_eq!(rows[1]["components"][0]["label"], "é".repeat(80));
}

#[test]
fn only_a_button_that_asks_for_text_opens_a_text_box() {
    let buttons = [
        button("7:1:0", "Leave", false),
        button("7:1:text", &"Answer ".repeat(10), true),
    ];
    let sent = serde_json::to_value(button_rows(&buttons)).unwrap();
    let rows: Vec<ActionRow> = serde_json::from_value(sent.clone()).unwrap();
    let pressed = |index: usize| {
        let id = sent[0]["components"][index]["custom_id"].as_str().unwrap();
        text_box(id, &rows).map(|text_box| serde_json::to_value(text_box).unwrap())
    };

    assert_eq!(pressed(0), None);
    let text_box = pressed(1).unwrap();
    assert_eq!(text_box["custom_id"], "7:1:text");
    assert_eq!(text_box["title"], "Answer ".repeat(10)[..45]);
}
