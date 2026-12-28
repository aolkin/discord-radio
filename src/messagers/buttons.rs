use poise::serenity_prelude::{
    ActionRow, ActionRowComponent, ButtonKind, CreateActionRow, CreateButton, CreateInputText,
    CreateModal, InputTextStyle,
};
use serde::{Deserialize, Serialize};
use serenity::model::id::{MessageId, UserId};

const ASKS_TEXT_PREFIX: &str = "text:";
const BUTTONS_PER_ROW: usize = 5;
const MAX_LABEL_CHARS: usize = 80;
const MAX_TITLE_CHARS: usize = 45;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Button {
    pub id: String,
    pub label: String,
    /// Pressing the button opens a text box, and the press arrives once the text is submitted.
    pub asks_text: bool,
}

#[derive(Debug, Clone)]
pub struct ButtonPress {
    pub button: String,
    /// The interaction token, which Discord accepts for 15 minutes.
    pub token: String,
    pub user_id: UserId,
    pub message_id: MessageId,
    pub text: Option<String>,
}

pub fn button_rows(buttons: &[Button]) -> Vec<CreateActionRow> {
    buttons
        .chunks(BUTTONS_PER_ROW)
        .map(|row| CreateActionRow::Buttons(row.iter().map(create_button).collect()))
        .collect()
}

fn create_button(button: &Button) -> CreateButton {
    let prefix = if button.asks_text {
        ASKS_TEXT_PREFIX
    } else {
        ""
    };
    CreateButton::new(format!("{prefix}{}", button.id))
        .label(first_chars(&button.label, MAX_LABEL_CHARS))
}

pub fn text_box(pressed: &str, rows: &[ActionRow]) -> Option<CreateModal> {
    let id = pressed.strip_prefix(ASKS_TEXT_PREFIX)?;
    let label = rows
        .iter()
        .flat_map(|row| &row.components)
        .find_map(|component| match component {
            ActionRowComponent::Button(button) => match &button.data {
                ButtonKind::NonLink { custom_id, .. } if custom_id == pressed => {
                    button.label.as_deref()
                }
                _ => None,
            },
            _ => None,
        })
        .unwrap_or_default();
    let title = first_chars(label, MAX_TITLE_CHARS);
    let input = CreateInputText::new(InputTextStyle::Short, title.clone(), "text");
    Some(CreateModal::new(id, title).components(vec![CreateActionRow::InputText(input)]))
}

pub fn submitted_text(rows: Vec<ActionRow>) -> Option<String> {
    rows.into_iter()
        .flat_map(|row| row.components)
        .find_map(|component| match component {
            ActionRowComponent::InputText(input) => input.value,
            _ => None,
        })
}

fn first_chars(text: &str, count: usize) -> String {
    text.chars().take(count).collect()
}

#[cfg(test)]
mod tests;
