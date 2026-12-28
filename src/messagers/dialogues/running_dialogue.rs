use super::definition::{Answer, DialogueDefinition, Step};
use crate::messagers::games::{
    Declarations, Event, RuleAction, RuleError, RuleRun, StoredValues, kept_values,
};
use crate::messagers::{
    Action, Button, ButtonPress, Destination, IncomingMessage, Messager, OutgoingMessage, Response,
};
use anyhow::{Context as _, bail, ensure};
use chrono::Utc;
use poise::serenity_prelude::constants::MESSAGE_CODE_LIMIT;
use serde::{Deserialize, Serialize};
use serenity::model::guild::Guild;
use serenity::model::id::UserId;
use std::sync::Arc;

const START: &str = "start";
const DIRECT_START: &str = "direct_start";
/// No choice has an empty id.
const TYPED: &str = "";

const DEAD_BUTTON: &str = "That button no longer works.";

const INVITED: &str = "I sent you a direct message. Continue there.";

const CANNOT_INVITE: &str = "I could not send you a direct message. Check that you allow them from this server, then try again.";

#[derive(Debug, Serialize, Deserialize)]
pub struct RunningDialogue {
    /// Part of every button's id, because each messager of a channel hears every press.
    id: u64,
    definition: DialogueDefinition,
    mode: ConversationMode,
    settings: Arc<StoredValues>,
    shared_vars: StoredValues,
    conversations: Vec<Conversation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    latest_error: Option<RuleError>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationMode {
    Shared,
    /// Each player has their own, in direct messages.
    DirectMessages,
}

#[derive(Debug, Deserialize)]
pub struct DialogueConfig {
    #[serde(default)]
    pub settings: StoredValues,
    pub mode: ConversationMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Conversation {
    /// None for the one that everyone shares.
    player: Option<UserId>,
    /// The step's id.
    step: String,
    /// Changes each time a step is shown. None once the conversation has ended.
    turn: Option<u64>,
    /// What the player typed to get to the step. Empty after a button.
    typed: String,
    vars: StoredValues,
}

impl Conversation {
    fn destination(&self) -> Destination {
        self.player
            .map_or(Destination::Channel, Destination::DirectMessages)
    }
}

struct Vars {
    shared: StoredValues,
    own: StoredValues,
}

impl Vars {
    fn split(all: StoredValues, declarations: &Declarations) -> Self {
        let (shared, own) = all
            .into_iter()
            .partition(|(name, _)| declarations.var(name).is_some_and(|var| var.shared));
        Self { shared, own }
    }
}

impl RunningDialogue {
    pub fn new(definition: DialogueDefinition, config: &DialogueConfig) -> anyhow::Result<Self> {
        let declarations = &definition.declarations;
        Ok(Self {
            id: rand::random(),
            mode: config.mode,
            settings: Arc::new(declarations.fill_settings(&config.settings)?),
            shared_vars: Vars::split(declarations.initial_vars()?, declarations).shared,
            conversations: Vec::new(),
            latest_error: None,
            definition,
        })
    }

    pub fn check_guild(&self, guild: &Guild) -> anyhow::Result<()> {
        self.definition
            .declarations
            .check_guild(&self.settings, guild)
    }

    fn change_mode(&mut self, mode: ConversationMode, active: bool) -> Vec<Response> {
        if self.mode == mode {
            return Vec::new();
        }
        self.mode = mode;
        self.conversations.clear();
        self.open(active)
    }

    fn open(&mut self, active: bool) -> Vec<Response> {
        if !active {
            return Vec::new();
        }
        let opened = match self.mode {
            ConversationMode::Shared => self.begin(None),
            ConversationMode::DirectMessages => self
                .introduce(None, START)
                .map(|intro| vec![Response::immediate(Action::Message(intro))]),
        };
        opened.unwrap_or_else(|e| {
            self.record(&e, None);
            Vec::new()
        })
    }

    fn introduce(&self, player: Option<UserId>, start: &str) -> anyhow::Result<OutgoingMessage> {
        let run = self.rule_run(&self.initial_vars()?, player, "");
        let start = Button {
            id: self.button_id(start),
            label: "Start".to_string(),
            asks_text: false,
        };
        let intro = shown(&run, &self.definition.intro).context("intro")?;
        Ok(OutgoingMessage {
            buttons: vec![start],
            ..OutgoingMessage::text(intro)
        })
    }

    fn invite(&self, press: &ButtonPress) -> anyhow::Result<Vec<Response>> {
        let player = press.user_id;
        let invitation = OutgoingMessage {
            to: Destination::DirectMessages(player),
            chained: vec![note(press, INVITED)],
            on_failure: vec![note(press, CANNOT_INVITE)],
            ..self.introduce(Some(player), DIRECT_START)?
        };
        Ok(vec![Response::immediate(Action::Message(invitation))])
    }

    fn start(&mut self, press: &ButtonPress) -> anyhow::Result<Vec<Response>> {
        let player = Some(press.user_id);
        let open = self
            .conversations
            .iter()
            .find(|conversation| conversation.player == player && conversation.turn.is_some());
        match open {
            Some(conversation) => {
                let run = self.rule_run(&conversation.vars, player, &conversation.typed);
                self.show(run, conversation.clone())
            }
            None => self.begin(player),
        }
    }

    fn begin(&mut self, player: Option<UserId>) -> anyhow::Result<Vec<Response>> {
        let first = self.definition.steps.first();
        let conversation = Conversation {
            player,
            step: first.context("the dialogue has no steps")?.id.clone(),
            turn: None,
            typed: String::new(),
            vars: self.initial_vars()?,
        };
        let run = self.rule_run(&conversation.vars, player, "");
        self.enter(run, conversation)
    }

    fn answer(&mut self, button: &str, press: &ButtonPress) -> anyhow::Result<Vec<Response>> {
        let Some((mut conversation, pressed)) = button
            .split_once(':')
            .and_then(|(turn, pressed)| Some((self.at_turn(turn)?.clone(), pressed)))
        else {
            return Ok(vec![note(press, DEAD_BUTTON)]);
        };
        let player = Some(press.user_id);
        let typed = press.text.as_ref().unwrap_or(&conversation.typed);
        let run = self.rule_run(&conversation.vars, player, typed);
        let step = self.definition.step(&conversation.step)?;
        let place = || format!("step '{}'", step.label());
        let remove_buttons = Response::immediate(Action::RemoveButtons {
            interaction_token: press.token.clone(),
        });
        let Some(answer) = pick(&run, step, pressed).with_context(place)? else {
            if let Some(typed) = step.typed.as_ref().filter(|_| pressed == TYPED) {
                let text = shown(&run, &typed.no_match).with_context(place)?;
                return Ok(vec![message(text, Vec::new(), conversation.destination())]);
            }
            let mut responses = vec![note(press, DEAD_BUTTON), remove_buttons];
            let run = self.rule_run(&conversation.vars, player, &conversation.typed);
            responses.extend(self.show(run, conversation)?);
            return Ok(responses);
        };
        conversation.typed = press.text.clone().unwrap_or_default();
        let mut run = self.rule_run(&conversation.vars, player, &conversation.typed);
        run.responses.push(remove_buttons);
        act(&mut run, &answer.actions).with_context(place)?;
        conversation.step.clone_from(&answer.goto);
        self.enter(run, conversation)
    }

    fn enter(
        &mut self,
        mut run: RuleRun,
        conversation: Conversation,
    ) -> anyhow::Result<Vec<Response>> {
        let step = self.definition.step(&conversation.step)?;
        act(&mut run, &step.actions).with_context(|| format!("step '{}'", step.label()))?;
        self.show(run, conversation)
    }

    /// Nothing about the dialogue changes unless the whole turn succeeds.
    fn show(
        &mut self,
        mut run: RuleRun,
        mut conversation: Conversation,
    ) -> anyhow::Result<Vec<Response>> {
        let step = self.definition.step(&conversation.step)?;
        conversation.turn = self
            .send_step(&mut run, step)
            .with_context(|| format!("step '{}'", step.label()))?;
        for response in &mut run.responses {
            if let Action::Message(message) = &mut response.action {
                message.to = conversation.destination();
            }
        }

        let vars = Vars::split(run.vars, &self.definition.declarations);
        self.shared_vars = vars.shared;
        conversation.vars = vars.own;
        let replaced = self
            .conversations
            .iter_mut()
            .find(|kept| kept.player == conversation.player);
        if let Some(kept) = replaced {
            *kept = conversation;
        } else {
            self.conversations.push(conversation);
        }
        Ok(run.responses)
    }

    /// Returns the new turn, or None when the step has no way out.
    fn send_step(&self, run: &mut RuleRun, step: &Step) -> anyhow::Result<Option<u64>> {
        let turn: u64 = rand::random();
        let mut buttons = Vec::new();
        for choice in &step.choices {
            if holds(run, &choice.answer)? {
                buttons.push(Button {
                    id: self.button_id(&format!("{turn}:{}", choice.id)),
                    label: shown(run, &choice.label)?,
                    asks_text: false,
                });
            }
        }
        if let Some(typed) = &step.typed {
            buttons.push(Button {
                id: self.button_id(&format!("{turn}:{TYPED}")),
                label: shown(run, &typed.label)?,
                asks_text: true,
            });
        }
        let goes_on = !buttons.is_empty();
        let text = shown(run, &step.text)?;
        run.responses
            .push(message(text, buttons, Destination::Channel));
        Ok(goes_on.then_some(turn))
    }

    fn rule_run(&self, vars: &StoredValues, player: Option<UserId>, typed: &str) -> RuleRun {
        let mut vars = vars.clone();
        vars.extend(self.shared_vars.clone());
        let event = Event::DialogueTurn {
            player,
            typed: typed.to_string(),
        };
        let declarations = &self.definition.declarations;
        RuleRun::new(declarations, &self.settings, &vars, event, Utc::now())
    }

    fn initial_vars(&self) -> anyhow::Result<StoredValues> {
        let declarations = &self.definition.declarations;
        Ok(Vars::split(declarations.initial_vars()?, declarations).own)
    }

    fn at_turn(&self, turn: &str) -> Option<&Conversation> {
        let turn: u64 = turn.parse().ok()?;
        self.conversations
            .iter()
            .find(|conversation| conversation.turn == Some(turn))
    }

    fn button_id(&self, button: &str) -> String {
        format!("{}:{button}", self.id)
    }

    fn record(&mut self, error: &anyhow::Error, message: Option<String>) {
        let problem = format!("{error:#}");
        tracing::error!("Dialogue {:?} failed: {problem}", self.definition.name);
        self.latest_error = Some(RuleError { problem, message });
    }
}

fn act(run: &mut RuleRun, actions: &[RuleAction]) -> anyhow::Result<()> {
    run.act_all(actions)?;
    match run.errors.pop() {
        Some(problem) => bail!(problem),
        None => Ok(()),
    }
}

fn pick<'a>(run: &RuleRun, step: &'a Step, pressed: &str) -> anyhow::Result<Option<&'a Answer>> {
    let choices = step.choices.iter().filter(|choice| choice.id == pressed);
    let typed = step.typed.iter().filter(|_| pressed == TYPED);
    for answer in choices
        .map(|choice| &choice.answer)
        .chain(typed.flat_map(|typed| &typed.answers))
    {
        if holds(run, answer)? {
            return Ok(Some(answer));
        }
    }
    Ok(None)
}

fn holds(run: &RuleRun, answer: &Answer) -> anyhow::Result<bool> {
    for condition in &answer.conditions {
        if !run.condition_holds(condition)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Discord refuses other texts, and a step that is never sent leaves its players without buttons.
fn shown(run: &RuleRun, text: &str) -> anyhow::Result<String> {
    let text = run.render(text)?;
    ensure!(!text.trim().is_empty(), "the text is empty");
    ensure!(
        text.chars().count() <= MESSAGE_CODE_LIMIT,
        "the text has more than {MESSAGE_CODE_LIMIT} characters"
    );
    Ok(text)
}

fn message(content: String, buttons: Vec<Button>, to: Destination) -> Response {
    Response::immediate(Action::Message(OutgoingMessage {
        buttons,
        to,
        ..OutgoingMessage::text(content)
    }))
}

fn note(press: &ButtonPress, text: &str) -> Response {
    let to = Destination::Private {
        interaction_token: press.token.clone(),
    };
    message(text.to_string(), Vec::new(), to)
}

#[typetag::serde(name = "Dialogue")]
impl Messager for RunningDialogue {
    fn handle(&mut self, _message: &IncomingMessage) -> Vec<Response> {
        Vec::new()
    }

    fn configure(
        &mut self,
        config: serde_json::Value,
        guild: &Guild,
        active: bool,
    ) -> anyhow::Result<Vec<Response>> {
        let config: DialogueConfig =
            serde_json::from_value(config).context("reading the settings")?;
        let declarations = &self.definition.declarations;
        let settings = declarations.fill_settings(&config.settings)?;
        declarations.check_guild(&settings, guild)?;
        self.settings = Arc::new(settings);
        Ok(self.change_mode(config.mode, active))
    }

    fn dialogue_name(&self) -> Option<&str> {
        Some(&self.definition.name)
    }

    fn update_dialogue(
        &mut self,
        definition: &DialogueDefinition,
        active: bool,
    ) -> anyhow::Result<Vec<Response>> {
        let (new, old) = (&definition.declarations, &self.definition.declarations);
        let settings = kept_values(&new.settings, &old.settings, &self.settings)?;
        let kept_vars = |stored: &StoredValues| -> anyhow::Result<Vars> {
            Ok(Vars::split(kept_values(&new.vars, &old.vars, stored)?, new))
        };
        let shared_vars = kept_vars(&self.shared_vars)?.shared;
        let mut conversations = self.conversations.clone();
        let mut shared_ended = false;
        for conversation in &mut conversations {
            conversation.vars = kept_vars(&conversation.vars)?.own;
            if conversation.turn.is_some() && definition.step(&conversation.step).is_err() {
                conversation.turn = None;
                shared_ended |= conversation.player.is_none();
            }
        }
        self.settings = Arc::new(settings);
        self.shared_vars = shared_vars;
        self.conversations = conversations;
        self.definition = definition.clone();
        Ok(if shared_ended {
            self.open(active)
        } else {
            Vec::new()
        })
    }

    fn activated(&mut self, active: bool) -> Vec<Response> {
        self.open(active)
    }

    fn button_pressed(&mut self, press: &ButtonPress) -> Vec<Response> {
        let Some(button) = press.button.strip_prefix(&self.button_id("")) else {
            return Vec::new();
        };
        let pressed = match (button, self.mode) {
            (START, ConversationMode::DirectMessages) => self.invite(press),
            (DIRECT_START, ConversationMode::DirectMessages) => self.start(press),
            _ => self.answer(button, press),
        };
        pressed.unwrap_or_else(|e| {
            self.record(&e, press.text.clone());
            vec![note(press, "Something went wrong.")]
        })
    }
}
