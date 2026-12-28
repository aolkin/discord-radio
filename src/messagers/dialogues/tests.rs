use super::definition::DialogueDefinition;
use super::running_dialogue::{ConversationMode, DialogueConfig, RunningDialogue};
use crate::messagers::{Action, Button, ButtonPress, Destination, MessagerBinding, Response};
use serde_json::{Value as Json, json};
use serenity::model::guild::Guild;
use serenity::model::id::{ChannelId, GuildId, MessageId, UserId};
use std::collections::VecDeque;

const DEAD_BUTTON: &str = "private: That button no longer works.";
const FAILED: &str = "private: Something went wrong.";

fn gatekeeper() -> Json {
    serde_json::from_str(include_str!("../../../examples/dialogues/gatekeeper.json")).unwrap()
}

/// A dialogue with the buttons its channel has seen, oldest first.
struct Channel {
    binding: MessagerBinding,
    buttons: Vec<Button>,
    refuses_direct_messages: bool,
}

impl Channel {
    fn new(definition: Json, mode: ConversationMode) -> Self {
        let definition: DialogueDefinition = serde_json::from_value(definition).unwrap();
        definition.check().unwrap();
        let config = DialogueConfig {
            settings: serde_json::from_value(json!({})).unwrap(),
            mode,
        };
        let binding = MessagerBinding::new(
            GuildId::new(1),
            ChannelId::new(2),
            "test".to_string(),
            Box::new(RunningDialogue::new(definition, &config).unwrap()),
        );
        Self {
            binding,
            buttons: Vec::new(),
            refuses_direct_messages: false,
        }
    }

    fn turn(&mut self, active: bool) -> Vec<String> {
        let responses = self.binding.activate(active);
        self.run_all(responses)
    }

    fn button(&self, label: &str) -> Button {
        let mut buttons = self.buttons.iter().rev();
        let button = buttons.find(|button| button.label == label).cloned();
        button.unwrap_or_else(|| panic!("there is no button {label:?}"))
    }

    fn press(&mut self, player: u64, button: &Button, text: Option<&str>) -> Vec<String> {
        assert_eq!(button.asks_text, text.is_some());
        let press = ButtonPress {
            button: button.id.clone(),
            token: "token".to_string(),
            user_id: UserId::new(player),
            text: text.map(str::to_string),
        };
        let responses = self.binding.handler.button_pressed(&press);
        self.run_all(responses)
    }

    fn choose(&mut self, player: u64, label: &str) -> Vec<String> {
        self.press(player, &self.button(label), None)
    }

    fn configure(&mut self, settings: Json, mode: &str) -> Vec<String> {
        let config = json!({"settings": settings, "mode": mode});
        let responses = self
            .binding
            .handler
            .configure(config, &guild(), self.binding.active)
            .unwrap();
        self.run_all(responses)
    }

    fn update(&mut self, definition: Json) -> Vec<String> {
        let definition: DialogueDefinition = serde_json::from_value(definition).unwrap();
        definition.check().unwrap();
        self.binding.update_dialogue(&definition).unwrap();
        self.restart();
        let ready = self.binding.get_ready_actions();
        self.run(ready)
    }

    fn restart(&mut self) {
        let saved = serde_json::to_string(&self.binding).unwrap();
        self.binding = serde_json::from_str(&saved).unwrap();
    }

    fn run_all(&mut self, responses: Vec<Response>) -> Vec<String> {
        let ready = self.binding.extract_ready(None, responses);
        self.run(ready)
    }

    fn run(&mut self, mut ready: VecDeque<(MessageId, Action)>) -> Vec<String> {
        let mut seen = Vec::new();
        while let Some((target, action)) = ready.pop_front() {
            match action {
                Action::Message(message) => {
                    let to = match message.to {
                        Destination::Channel => String::new(),
                        Destination::Private { .. } => "private: ".to_string(),
                        Destination::DirectMessages(_) if self.refuses_direct_messages => {
                            ready.extend(
                                self.binding.extract_ready(Some(target), message.on_failure),
                            );
                            continue;
                        }
                        Destination::DirectMessages(user) => format!("to {user}: "),
                    };
                    ready.extend(self.binding.extract_ready(Some(target), message.chained));
                    let labels = message.buttons.iter().map(|b| format!(" [{}]", b.label));
                    let labels: String = labels.collect();
                    seen.push(format!("{to}{}{labels}", message.contents.content));
                    self.buttons.extend(message.buttons);
                }
                Action::RemoveButtons { .. } => seen.push("remove buttons".to_string()),
                action => panic!("unexpected {action:?}"),
            }
        }
        seen
    }

    fn state(&self) -> Json {
        serde_json::to_value(&self.binding.handler).unwrap()
    }
}

const GATE: &str = "\"What do you want?\" [What is behind the gate?] [Nothing]";
const GATE_AGAIN: &str = "\"What do you want?\" [Let me in] [Nothing]";
const STORY: &str = "\"A city, for those who can answer me.\" [Go on]";
const RIDDLE: &str = "\"What fish is also a blade?\" [Step back] [Answer]";

#[test]
fn everyone_plays_a_shared_conversation() {
    let mut channel = Channel::new(gatekeeper(), ConversationMode::Shared);
    assert_eq!(channel.turn(true), [GATE]);
    let ask = channel.button("What is behind the gate?");
    assert_eq!(channel.press(1, &ask, None), ["remove buttons", STORY]);
    assert_eq!(channel.press(1, &ask, None), [DEAD_BUTTON]);
    assert_eq!(channel.choose(2, "Go on"), ["remove buttons", GATE_AGAIN]);
    channel.choose(1, "Let me in");

    channel.restart();
    let answer = channel.button("Answer");
    assert_eq!(channel.press(2, &answer, Some("cod")), ["\"cod? No.\""]);
    assert_eq!(
        channel.press(2, &answer, Some(" Swordfish ")),
        [
            "remove buttons",
            "The gate swings open.",
            "Let in so far: <@2>."
        ]
    );
    assert_eq!(channel.state()["conversations"][0]["turn"], Json::Null);

    channel.turn(false);
    assert_eq!(channel.turn(true), [GATE]);
    assert_eq!(
        channel.state()["conversations"].as_array().unwrap().len(),
        1
    );
}

#[test]
fn each_player_starts_in_the_channel_and_plays_in_direct_messages() {
    let intro = "A gatekeeper blocks the road. [Start]";
    let mut channel = Channel::new(gatekeeper(), ConversationMode::DirectMessages);
    assert_eq!(channel.turn(true), [intro]);
    let start = channel.button("Start");
    channel.refuses_direct_messages = true;
    assert_eq!(
        channel.press(1, &start, None),
        [
            "private: I could not send you a direct message. Check that you allow them from this server, then try again."
        ]
    );
    channel.refuses_direct_messages = false;
    for player in [1, 2] {
        let direct = |text: &str| format!("to {player}: {text}");
        assert_eq!(
            channel.press(player, &start, None),
            [
                direct(intro),
                "private: I sent you a direct message. Continue there.".to_string()
            ]
        );
        let conversations = channel.state()["conversations"].clone();
        assert_eq!(conversations.as_array().unwrap().len() as u64, player - 1);

        let direct_start = channel.button("Start");
        assert_eq!(channel.press(player, &direct_start, None), [direct(GATE)]);
        for label in ["What is behind the gate?", "Go on", "Let me in"] {
            channel.choose(player, label);
        }
        let old = channel.button("Answer");
        assert_eq!(channel.press(player, &direct_start, None), [direct(RIDDLE)]);
        assert_eq!(channel.press(player, &old, Some("cod")), [DEAD_BUTTON]);
        let answer = channel.button("Answer");
        assert_eq!(
            channel.press(player, &answer, Some("cod")),
            [direct("\"cod? No.\"")]
        );
        let let_in = ["<@1>", "<@1>, <@2>"][player as usize - 1];
        assert_eq!(
            channel.press(player, &answer, Some("swordfish")),
            [
                "remove buttons".to_string(),
                direct("The gate swings open."),
                direct(&format!("Let in so far: {let_in}."))
            ]
        );
        assert_eq!(channel.press(player, &direct_start, None), [direct(GATE)]);
    }
    assert_eq!(
        channel.state()["conversations"].as_array().unwrap().len(),
        2
    );
}

#[test]
fn a_step_keeps_the_typed_text_and_replaces_a_choice_that_stopped_holding() {
    let choice = |label: &str| {
        json!({"id": label, "label": label, "goto": "end", "conditions": [
            {"left": {"message": "text"}, "op": "contains", "right": {"value": "fish"}, "not": false},
            {"left": {"setting": "dish"}, "op": "equals", "right": {"value": label}, "not": false},
        ]})
    };
    let definition = json!({
        "name": "test",
        "settings": [{"name": "dish", "type": "text", "default": "Soup"}],
        "intro": "Hi",
        "steps": [
            {"id": "ask", "text": "Food?", "typed": {
                "label": "Say", "answers": [{"goto": "menu"}], "no_match": "No",
            }},
            {"id": "menu", "text": "{message text}", "choices": [choice("Soup"), choice("Pie")]},
            {"id": "end", "text": "You typed '{message text}'."},
        ],
    });
    let mut channel = Channel::new(definition, ConversationMode::DirectMessages);
    channel.turn(true);
    channel.choose(1, "Start");
    channel.choose(1, "Start");
    let say = channel.button("Say");
    let menu = "to 1: a fish [Soup]";
    assert_eq!(
        channel.press(1, &say, Some("a fish")),
        ["remove buttons", menu]
    );
    assert_eq!(channel.choose(1, "Start"), [menu]);
    channel.configure(json!({"dish": "Pie"}), "direct_messages");
    assert_eq!(
        channel.choose(1, "Soup"),
        [DEAD_BUTTON, "remove buttons", "to 1: a fish [Pie]"]
    );
    assert_eq!(
        channel.choose(1, "Pie"),
        ["remove buttons", "to 1: You typed ''."]
    );
}

#[test]
fn a_failed_turn_changes_nothing() {
    let set = json!({"type": "set", "var": "said", "value": {"value": "changed"}});
    let send = json!({"type": "send", "text": "hello"});
    let script = |code: &str| json!({"type": "script", "code": code});
    let failing = [
        json!({"type": "increase", "var": "total", "by": {"value": 1e308}}),
        json!({"type": "set", "var": "text", "value": {"value": ""}}),
        json!({"type": "if", "condition": {"script": "1"}}),
        script(r#"react("✅")"#),
        script(r#"send("hi", true)"#),
        script("message.mentions"),
    ];
    let mut choices: Vec<_> = failing
        .iter()
        .enumerate()
        .map(|(index, action)| {
            json!({"id": index.to_string(), "label": index.to_string(), "actions": [set, send, action], "goto": "end"})
        })
        .collect();
    choices.push(json!({"id": "broken", "label": failing.len().to_string(), "goto": "broken"}));
    choices.push(json!({"id": "fine", "label": "Fine", "goto": "end"}));
    let definition = json!({
        "name": "test",
        "vars": [
            {"name": "said", "type": "text", "shared": true},
            {"name": "total", "type": "number", "initial": 1e308},
            {"name": "text", "type": "text", "initial": "Bye"},
        ],
        "intro": "Hi",
        "steps": [
            {"id": "ask", "text": "Well?", "choices": choices},
            {"id": "broken", "text": "Never", "actions": [failing[0]]},
            {"id": "end", "text": "{text}"},
        ],
    });
    let mut channel = Channel::new(definition, ConversationMode::Shared);
    channel.turn(true);
    let before = channel.state();
    for index in 0..=failing.len() {
        assert_eq!(channel.choose(1, &index.to_string()), [FAILED], "{index}");
        let mut after = channel.state();
        let error = after.as_object_mut().unwrap().remove("latest_error");
        assert!(error.is_some(), "{index}");
        assert_eq!(after, before, "{index}");
    }
    assert_eq!(channel.choose(1, "Fine"), ["remove buttons", "Bye"]);
}

fn guild() -> Guild {
    let empty = json!([]);
    serde_json::from_value(json!({
        "id": "1", "name": "server", "owner_id": "1", "afk_timeout": 60,
        "verification_level": 0, "default_message_notifications": 0,
        "explicit_content_filter": 0, "mfa_level": 0, "system_channel_flags": 0,
        "premium_tier": 0, "preferred_locale": "en-US", "nsfw_level": 0,
        "premium_progress_bar_enabled": false, "joined_at": "2026-01-01T00:00:00Z",
        "large": false, "member_count": 1,
        "roles": empty, "emojis": empty, "features": empty, "stickers": empty,
        "voice_states": empty, "members": empty, "channels": empty, "threads": empty,
        "presences": empty, "stage_instances": empty, "guild_scheduled_events": empty,
    }))
    .unwrap()
}

#[test]
fn only_a_changed_mode_restarts_the_conversations() {
    let mut channel = Channel::new(gatekeeper(), ConversationMode::Shared);
    assert_eq!(channel.configure(json!({}), "direct_messages"), [""; 0]);
    channel.configure(json!({}), "shared");
    channel.turn(true);
    channel.choose(1, "What is behind the gate?");
    channel.choose(1, "Go on");
    channel.choose(1, "Let me in");
    assert_eq!(channel.configure(json!({}), "shared"), [""; 0]);
    let old = channel.button("Step back");
    assert_eq!(
        channel.configure(json!({}), "direct_messages"),
        ["A gatekeeper blocks the road. [Start]"]
    );
    assert_eq!(channel.press(1, &old, None), [DEAD_BUTTON]);
    channel.choose(1, "Start");
    assert_eq!(channel.choose(1, "Start"), [format!("to 1: {GATE}")]);
}

#[test]
fn definitions_that_cannot_work_are_refused() {
    let send = |text: &str| json!([{"type": "send", "text": text}]);
    for (place, value, problem) in [
        ("/intro", json!(" "), "intro: the text is empty"),
        ("/steps", json!([]), "at least one step"),
        (
            "/steps/1/id",
            json!("gate"),
            "step 'gate': the id is used twice",
        ),
        (
            "/steps/0/choices/1/id",
            json!("ask"),
            "step 'gate': choice 2: the id is used twice",
        ),
        (
            "/steps/0/choices/0/id",
            json!(""),
            "choice 1: the id is empty",
        ),
        (
            "/steps/0/choices/0/id",
            json!("a".repeat(59)),
            "choice 1: the id is longer than 58 bytes",
        ),
        (
            "/steps/0/text",
            json!("{nobody}"),
            "step 'gate': there is no value 'nobody'",
        ),
        (
            "/steps/0/choices/2/goto",
            json!("nowhere"),
            "step 'gate': choice 3: there is no step 'nowhere'",
        ),
        (
            "/steps/0/choices/0/label",
            json!(""),
            "choice 1: label: the text is empty",
        ),
        (
            "/steps/2/typed/no_match",
            json!(""),
            "no answer matches: the text is empty",
        ),
        (
            "/steps/2/typed/answers/0/goto",
            json!("nowhere"),
            "typed answer 1: there is no step",
        ),
        (
            "/steps/0/actions",
            send("{message mentions}"),
            "needs a player's message",
        ),
        (
            "/steps/0/actions",
            send("{changed setting}"),
            "needs a settings change",
        ),
        (
            "/steps/0/actions",
            json!([{"type": "react", "emoji": {"value": "✅"}}]),
            "a reaction needs a player's message",
        ),
        (
            "/steps/0/choices",
            json!(vec![json!({"id": "a", "label": "a", "goto": "gate"}); 26]),
            "at most 25 buttons",
        ),
        (
            "/steps/0/choices/0",
            json!({"id": "a", "label": "a", "goto": "gate", "action": []}),
            "unknown field `action`",
        ),
    ] {
        let mut definition = gatekeeper();
        *definition.pointer_mut(place).unwrap() = value;
        let checked = serde_json::from_value::<DialogueDefinition>(definition)
            .map_err(anyhow::Error::from)
            .and_then(|definition| definition.check());
        let refused = format!("{:#}", checked.unwrap_err());
        assert!(refused.contains(problem), "{place}: {refused}");
    }
}

/// The gatekeeper with some of its values replaced.
fn edited<const N: usize>(edits: [(&str, Json); N]) -> Json {
    let mut definition = gatekeeper();
    for (place, value) in edits {
        *definition.pointer_mut(place).unwrap() = value;
    }
    definition
}

fn without_the_riddle() -> Json {
    let mut definition = edited([("/steps/0/choices/1/goto", json!("open"))]);
    definition["steps"].as_array_mut().unwrap().remove(2);
    definition
}

#[test]
fn a_visible_button_does_what_the_edited_dialogue_says() {
    let mut channel = Channel::new(gatekeeper(), ConversationMode::Shared);
    channel.turn(true);
    let mut reordered = edited([
        ("/steps/0/text", json!("Well?")),
        ("/steps/0/choices/0/goto", json!("riddle")),
    ]);
    reordered["steps"][0]["name"] = json!("The gate");
    let choices = reordered["steps"][0]["choices"].as_array_mut().unwrap();
    choices.reverse();
    assert_eq!(channel.update(reordered), [""; 0]);
    assert_eq!(
        channel.choose(1, "What is behind the gate?"),
        ["remove buttons", RIDDLE]
    );

    let back = json!([{"id": "away", "label": "Walk away", "goto": "farewell"}]);
    let mut without_answer = edited([("/steps/2/choices", back)]);
    let riddle = without_answer["steps"][2].as_object_mut().unwrap();
    riddle.remove("typed");
    channel.update(without_answer);
    let answer = channel.button("Answer");
    let riddle = "\"What fish is also a blade?\" [Walk away]";
    assert_eq!(
        channel.press(1, &answer, Some("swordfish")),
        [DEAD_BUTTON, "remove buttons", riddle]
    );
    channel.update(gatekeeper());
    assert_eq!(
        channel.choose(1, "Walk away"),
        [DEAD_BUTTON, "remove buttons", RIDDLE]
    );
}

#[test]
fn a_conversation_whose_step_is_gone_ends() {
    let to_the_riddle = ["What is behind the gate?", "Go on", "Let me in"];
    let mut channel = Channel::new(gatekeeper(), ConversationMode::DirectMessages);
    channel.turn(true);
    channel.choose(1, "Start");
    channel.choose(1, "Start");
    for label in to_the_riddle {
        channel.choose(1, label);
    }
    assert_eq!(channel.update(without_the_riddle()), [""; 0]);
    assert_eq!(channel.choose(1, "Step back"), [DEAD_BUTTON]);
    assert_eq!(channel.choose(1, "Start"), [format!("to 1: {GATE}")]);

    let mut channel = Channel::new(gatekeeper(), ConversationMode::Shared);
    channel.turn(true);
    for active in [true, false] {
        for label in to_the_riddle {
            channel.choose(1, label);
        }
        channel.turn(active);
        let sent = channel.update(without_the_riddle());
        if active {
            assert_eq!(sent, [GATE]);
        } else {
            assert_eq!(sent, [""; 0]);
            assert_eq!(channel.turn(true), [GATE]);
        }
        channel.update(gatekeeper());
        channel.turn(false);
        channel.turn(true);
    }
}

#[test]
fn an_edited_dialogue_keeps_the_values_that_still_fit() {
    let set = |var: &str| json!({"type": "set", "var": var, "value": {"value": "played"}});
    let names = ["own", "shared", "now shared", "now own", "gone var"];
    let var = |name: &str, shared: bool| json!({"name": name, "type": "text", "initial": "new", "shared": shared});
    let definition = |vars: Json, settings: Json| {
        json!({
            "name": "test", "settings": settings, "vars": vars, "intro": "Hi",
            "steps": [{"id": "ask", "text": "Well?", "choices": [{"id": "stay", "label": "Stay", "goto": "ask"}]}],
        })
    };
    let mut old = definition(
        json!(names.map(|name| var(name, ["shared", "now own"].contains(&name)))),
        json!([{"name": "kept", "type": "text"}, {"name": "gone", "type": "text"}]),
    );
    old["steps"][0]["actions"] = json!(names.map(set));
    let mut channel = Channel::new(old, ConversationMode::Shared);
    channel.configure(json!({"kept": "chosen"}), "shared");
    channel.turn(true);

    let vars = json!([
        var("own", false),
        var("shared", true),
        var("now shared", true),
        var("now own", false),
        var("added var", false),
    ]);
    let broken = json!([{"name": "added", "type": "number", "default": "x"}]);
    let broken = serde_json::from_value(definition(vars.clone(), broken)).unwrap();
    let before = channel.state();
    assert!(channel.binding.update_dialogue(&broken).is_err());
    assert_eq!(channel.state(), before);

    let settings = json!([
        {"name": "kept", "type": "text"},
        {"name": "added", "type": "number", "default": 4},
    ]);
    channel.update(definition(vars, settings));
    let state = channel.state();
    assert_eq!(state["settings"], json!({"kept": "chosen", "added": 4.0}));
    assert_eq!(
        state["shared_vars"],
        json!({"shared": "played", "now shared": "new"})
    );
    assert_eq!(
        state["conversations"][0]["vars"],
        json!({"own": "played", "now own": "new", "added var": "new"})
    );
}
