use super::definition::DialogueDefinition;
use super::running_dialogue::{ConversationMode, DialogueConfig, RunningDialogue};
use crate::messagers::{Action, Button, ButtonPress, Destination, MessagerBinding};
use serde_json::{Value as Json, json};
use serenity::model::guild::Guild;
use serenity::model::id::{ChannelId, GuildId, MessageId, UserId};
use std::collections::VecDeque;
use std::time::Duration;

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
        let ready = self.binding.activate(active);
        self.run(ready)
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
        let ready = self.binding.extract_ready(MessageId::new(1), responses);
        self.run(ready)
    }

    fn choose(&mut self, player: u64, label: &str) -> Vec<String> {
        self.press(player, &self.button(label), None)
    }

    fn configure(&mut self, settings: Json, mode: &str) -> Vec<String> {
        let config = json!({"settings": settings, "mode": mode});
        let responses = self.binding.handler.configure(config, &guild()).unwrap();
        let ready = self.binding.extract_ready(MessageId::new(1), responses);
        self.run(ready)
    }

    fn pass(&mut self, seconds: u64) -> Vec<String> {
        for pending in &mut self.binding.pending {
            pending.deadline -= Duration::from_secs(seconds);
        }
        let ready = self.binding.get_ready_actions();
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
                            ready.extend(self.binding.extract_ready(target, message.on_failure));
                            continue;
                        }
                        Destination::DirectMessages(user) => format!("to {user}: "),
                    };
                    ready.extend(self.binding.extract_ready(target, message.chained));
                    let labels = message.buttons.iter().map(|b| format!(" [{}]", b.label));
                    let labels: String = labels.collect();
                    seen.push(format!("{to}{}{labels}", message.contents.content));
                    self.buttons.extend(message.buttons);
                }
                Action::RemoveButtons { .. } => seen.push("remove buttons".to_string()),
                Action::StartTimer { timer, length } => self.binding.start_timer(timer, length),
                Action::CancelTimer(timer) => self.binding.cancel_timer(&timer),
                Action::TimerFinished(timer) => {
                    ready.extend(self.binding.finish_timer(target, &timer));
                }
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

    let saved = serde_json::to_string(&channel.binding).unwrap();
    channel.binding = serde_json::from_str(&saved).unwrap();
    let answer = channel.button("Answer");
    assert_eq!(channel.pass(119), [""; 0]);
    assert_eq!(channel.press(2, &answer, Some("cod")), ["\"cod? No.\""]);
    assert_eq!(
        channel.pass(1),
        ["The gatekeeper has fallen asleep. [Wake the gatekeeper]"]
    );
    assert_eq!(channel.press(2, &answer, Some("swordfish")), [DEAD_BUTTON]);
    channel.choose(1, "Wake the gatekeeper");
    channel.choose(1, "Let me in");
    let answer = channel.button("Answer");
    assert_eq!(
        channel.press(2, &answer, Some(" Swordfish ")),
        [
            "remove buttons",
            "The gate swings open.",
            "Let in so far: <@2>."
        ]
    );
    assert!(channel.binding.pending.is_empty());
    assert_eq!(channel.state()["conversations"][0]["turn"], Json::Null);

    channel.turn(false);
    assert_eq!(channel.turn(true), [GATE]);
    assert_eq!(
        channel.state()["conversations"].as_array().unwrap().len(),
        1
    );
}

#[test]
fn each_player_has_a_private_conversation_and_shares_the_shared_vars() {
    let mut channel = Channel::new(gatekeeper(), ConversationMode::PlayerPrivate);
    assert_eq!(
        channel.turn(true),
        ["A gatekeeper blocks the road. [Start]"]
    );
    let private = |text: &str| format!("private: {text}");
    for player in [1, 2] {
        assert_eq!(channel.choose(player, "Start"), [private(GATE)]);
        let ask = channel.button("What is behind the gate?");
        assert_eq!(
            channel.press(3, &ask, None),
            ["private: This conversation belongs to someone else."]
        );
        channel.press(player, &ask, None);
        channel.choose(player, "Go on");
        channel.choose(player, "Let me in");
        let old = channel.button("Answer");
        assert_eq!(channel.choose(player, "Start"), [private(RIDDLE)]);
        assert_eq!(channel.binding.pending.len(), 1);
        assert_eq!(channel.press(player, &old, Some("cod")), [DEAD_BUTTON]);
        let answer = channel.button("Answer");
        let opened = channel.press(player, &answer, Some("swordfish"));
        assert_eq!(opened[1], "private: The gate swings open.");
        let let_in = ["<@1>", "<@1>, <@2>"][player as usize - 1];
        assert_eq!(opened[2], private(&format!("Let in so far: {let_in}.")));
    }
    assert_eq!(channel.choose(1, "Start"), [private(GATE)]);
    assert_eq!(
        channel.state()["conversations"].as_array().unwrap().len(),
        2
    );

    for label in ["What is behind the gate?", "Go on", "Let me in"] {
        channel.choose(1, label);
    }
    channel.turn(false);
    assert_eq!(channel.pass(120), [""; 0]);
    channel.turn(true);
    assert_eq!(
        channel.pass(120),
        [private(
            "The gatekeeper has fallen asleep. [Wake the gatekeeper]"
        )]
    );
}

#[test]
fn a_player_starts_in_the_channel_and_plays_in_direct_messages() {
    let intro = "A gatekeeper blocks the road. [Start]";
    let mut channel = Channel::new(gatekeeper(), ConversationMode::PlayerDirect);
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
    let direct = |text: &str| format!("to 1: {text}");
    assert_eq!(
        channel.press(1, &start, None),
        [
            direct(intro),
            "private: I sent you a direct message. Continue there.".to_string()
        ]
    );
    assert_eq!(channel.state()["conversations"], json!([]));

    let direct_start = channel.button("Start");
    assert_eq!(channel.press(1, &direct_start, None), [direct(GATE)]);
    for label in ["What is behind the gate?", "Go on", "Let me in"] {
        channel.choose(1, label);
    }
    let answer = channel.button("Answer");
    assert_eq!(
        channel.press(1, &answer, Some("cod")),
        [direct("\"cod? No.\"")]
    );
    assert_eq!(
        channel.press(1, &answer, Some("swordfish")),
        [
            "remove buttons".to_string(),
            direct("The gate swings open."),
            direct("Let in so far: <@1>.")
        ]
    );
    assert_eq!(channel.press(1, &direct_start, None), [direct(GATE)]);

    channel.configure(json!({}), "player_public");
    assert_eq!(channel.press(1, &direct_start, None), [DEAD_BUTTON]);
}

#[test]
fn a_step_keeps_the_typed_text_and_replaces_a_choice_that_stopped_holding() {
    let choice = |label: &str| {
        json!({"label": label, "goto": "end", "conditions": [
            {"left": {"message": "text"}, "op": "contains", "right": {"value": "fish"}, "not": false},
            {"left": {"setting": "dish"}, "op": "equals", "right": {"value": label}, "not": false},
        ]})
    };
    let definition = json!({
        "name": "test",
        "settings": [{"name": "dish", "type": "text", "default": "Soup"}],
        "intro": "Hi",
        "steps": [
            {"name": "ask", "text": "Food?", "typed": {
                "label": "Say", "answers": [{"goto": "menu"}], "no_match": "No",
            }},
            {"name": "menu", "text": "{message text}", "choices": [choice("Soup"), choice("Pie")]},
            {"name": "end", "text": "You typed '{message text}'."},
        ],
    });
    let mut channel = Channel::new(definition, ConversationMode::PlayerPublic);
    channel.turn(true);
    channel.choose(1, "Start");
    let say = channel.button("Say");
    let menu = "a fish [Soup]";
    assert_eq!(
        channel.press(1, &say, Some("a fish")),
        ["remove buttons", menu]
    );
    assert_eq!(channel.choose(1, "Start"), [menu]);
    channel.configure(json!({"dish": "Pie"}), "player_public");
    assert_eq!(
        channel.choose(1, "Soup"),
        [DEAD_BUTTON, "remove buttons", "a fish [Pie]"]
    );
    assert_eq!(
        channel.choose(1, "Pie"),
        ["remove buttons", "You typed ''."]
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
        script(r#"start_timer("a", 1)"#),
        script(r#"react("✅")"#),
        script(r#"send("hi", true)"#),
        script("message.mentions"),
    ];
    let mut choices: Vec<_> = failing
        .iter()
        .enumerate()
        .map(|(index, action)| {
            json!({"label": index.to_string(), "actions": [set, send, action], "goto": "end"})
        })
        .collect();
    choices.push(json!({"label": "Fine", "goto": "end"}));
    let definition = json!({
        "name": "test",
        "vars": [
            {"name": "said", "type": "text", "shared": true},
            {"name": "total", "type": "number", "initial": 1e308},
            {"name": "text", "type": "text", "initial": "Bye"},
        ],
        "intro": "Hi",
        "steps": [
            {"name": "ask", "text": "Well?", "choices": choices, "timeout": {"seconds": {"value": 9}, "goto": "broken"}},
            {"name": "broken", "text": "Never", "actions": [failing[0]]},
            {"name": "end", "text": "{text}"},
        ],
    });
    let mut channel = Channel::new(definition, ConversationMode::Shared);
    channel.turn(true);
    let before = channel.state();
    for index in 0..failing.len() {
        assert_eq!(channel.choose(1, &index.to_string()), [FAILED], "{index}");
        let mut after = channel.state();
        let error = after.as_object_mut().unwrap().remove("latest_error");
        assert!(error.is_some(), "{index}");
        assert_eq!(after, before, "{index}");
    }
    for seconds in [9, 60] {
        assert_eq!(channel.pass(seconds), [""; 0]);
        assert_eq!(channel.binding.pending.len(), 1);
    }
    assert_eq!(channel.choose(1, "Fine"), ["remove buttons", "Bye"]);
    assert!(channel.binding.pending.is_empty());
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
    assert_eq!(channel.configure(json!({}), "player_public"), [""; 0]);
    channel.configure(json!({}), "shared");
    channel.turn(true);
    channel.choose(1, "What is behind the gate?");
    channel.choose(1, "Go on");
    channel.choose(1, "Let me in");
    assert_eq!(channel.configure(json!({}), "shared"), [""; 0]);
    let old = channel.button("Step back");
    assert_eq!(
        channel.configure(json!({}), "player_public"),
        ["A gatekeeper blocks the road. [Start]"]
    );
    assert!(channel.binding.pending.is_empty());
    assert_eq!(channel.press(1, &old, None), [DEAD_BUTTON]);
    assert_eq!(channel.choose(1, "Start"), [GATE]);
}

#[test]
fn definitions_that_cannot_work_are_refused() {
    let send = |text: &str| json!([{"type": "send", "text": text}]);
    for (place, value, problem) in [
        ("/intro", json!(" "), "intro: the text is empty"),
        ("/steps", json!([]), "at least one step"),
        (
            "/steps/1/name",
            json!("gate"),
            "step 'gate': the name is used twice",
        ),
        (
            "/steps/1/name",
            json!(" story"),
            "starts or ends with a space",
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
            "/steps/2/timeout/goto",
            json!("nowhere"),
            "timeout: there is no step",
        ),
        (
            "/steps/2/timeout/seconds",
            json!({"value": "soon"}),
            "timeout: ",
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
            "/steps/0/actions",
            json!([{"type": "cancel_timer", "timer": "a"}]),
            "no timers",
        ),
        (
            "/steps/0/choices",
            json!(vec![json!({"label": "a", "goto": "gate"}); 26]),
            "at most 25 buttons",
        ),
        (
            "/steps/0/choices/0",
            json!({"label": "a", "goto": "gate", "action": []}),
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

#[test]
fn a_timeout_that_cannot_start_does_not_keep_the_dialogue_from_opening() {
    let seconds =
        json!({"formula": {"op": "divide", "args": [{"value": 60}, {"setting": "speed"}]}});
    let definition = json!({
        "name": "test",
        "settings": [{"name": "speed", "type": "number", "default": 1}],
        "intro": "Hi",
        "steps": [
            {"name": "wait", "text": "Wait", "timeout": {"seconds": seconds, "goto": "end"}},
            {"name": "end", "text": "Done"},
        ],
    });
    let mut channel = Channel::new(definition, ConversationMode::PlayerPublic);
    channel.turn(true);
    channel.choose(1, "Start");
    channel.configure(json!({"speed": 0}), "player_public");
    channel.turn(false);
    assert_eq!(channel.pass(60), [""; 0]);
    assert_eq!(channel.turn(true), ["Hi [Start]"]);
    assert_eq!(channel.pass(60), ["Done"]);
}
