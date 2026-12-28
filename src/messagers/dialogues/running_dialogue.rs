use super::definition::{Answer, DialogueDefinition, Step};
use crate::messagers::games::{Declarations, Event, RuleAction, RuleError, RuleRun, StoredValues};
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
use std::time::Duration;

const START: &str = "start";
const DIRECT_START: &str = "direct_start";
const TYPED: &str = "text";

const DEAD_BUTTON: &str = "That button no longer works.";

const INVITED: &str = "I sent you a direct message. Continue there.";

const CANNOT_INVITE: &str = "I could not send you a direct message. Check that you allow them from this server, then try again.";

const TIMEOUT_RETRY: Duration = Duration::from_secs(60);

#[derive(Debug, Serialize, Deserialize)]
pub struct RunningDialogue {
    /// Part of every button's id, because each messager of a channel hears every press.
    id: u64,
    definition: DialogueDefinition,
    mode: ConversationMode,
    active: bool,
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
    PlayerPublic,
    PlayerPrivate,
    PlayerDirect,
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
    step: String,
    /// Changes each time a step is shown. None once the conversation has ended.
    turn: Option<u64>,
    /// What the player typed to get to the step. Empty after a button or a timeout.
    typed: String,
    vars: StoredValues,
    to: Destination,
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
            active: false,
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

    fn change_mode(&mut self, mode: ConversationMode) -> Vec<Response> {
        if self.mode == mode {
            return Vec::new();
        }
        self.mode = mode;
        let mut responses: Vec<_> = self
            .conversations
            .drain(..)
            .filter_map(|conversation| conversation.turn.map(cancel_timeout))
            .collect();
        if self.active {
            responses.extend(self.open());
        }
        responses
    }

    fn open(&mut self) -> Vec<Response> {
        let opened = match self.mode {
            ConversationMode::Shared => self.begin(None, Destination::Channel),
            ConversationMode::PlayerPublic
            | ConversationMode::PlayerPrivate
            | ConversationMode::PlayerDirect => self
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

    /// A timeout that comes due while the dialogue is off is lost.
    fn restart_timeouts(&mut self) -> Vec<Response> {
        let mut responses = Vec::new();
        for conversation in self.conversations.clone() {
            if let Some(turn) = conversation.turn {
                let restarted = self.restart_timeout(&conversation, turn);
                responses.extend(restarted.unwrap_or_else(|e| {
                    self.record(&e, None);
                    vec![retry_timeout(turn.to_string())]
                }));
            }
        }
        responses
    }

    fn restart_timeout(
        &self,
        conversation: &Conversation,
        turn: u64,
    ) -> anyhow::Result<Vec<Response>> {
        let step = self.definition.step(&conversation.step)?;
        let mut run = self.rule_run(&conversation.vars, conversation.player, &conversation.typed);
        start_timeout(&mut run, step, turn).with_context(|| format!("step '{}'", step.name))?;
        Ok(run.responses)
    }

    fn start(&mut self, press: &ButtonPress) -> anyhow::Result<Vec<Response>> {
        let player = Some(press.user_id);
        let to = self.destination(press);
        let open = self
            .conversations
            .iter()
            .find(|conversation| conversation.player == player && conversation.turn.is_some());
        match open {
            Some(conversation) => {
                let run = self.rule_run(&conversation.vars, player, &conversation.typed);
                let conversation = Conversation {
                    to,
                    ..conversation.clone()
                };
                self.show(run, conversation)
            }
            None => self.begin(player, to),
        }
    }

    fn begin(&mut self, player: Option<UserId>, to: Destination) -> anyhow::Result<Vec<Response>> {
        let first = self.definition.steps.first();
        let conversation = Conversation {
            player,
            step: first.context("the dialogue has no steps")?.name.clone(),
            turn: None,
            typed: String::new(),
            vars: self.initial_vars()?,
            to,
        };
        let run = self.rule_run(&conversation.vars, player, "");
        self.enter(run, conversation)
    }

    fn answer(&mut self, button: &str, press: &ButtonPress) -> anyhow::Result<Vec<Response>> {
        let to = self.destination(press);
        let Some((conversation, pressed)) = button
            .split_once(':')
            .and_then(|(turn, pressed)| Some((self.at_turn(turn)?, pressed)))
        else {
            return Ok(vec![note(press, DEAD_BUTTON)]);
        };
        if conversation
            .player
            .is_some_and(|player| player != press.user_id)
        {
            return Ok(vec![note(
                press,
                "This conversation belongs to someone else.",
            )]);
        }
        conversation.to = to;
        let mut conversation = conversation.clone();

        let player = Some(press.user_id);
        let typed = press.text.as_ref().unwrap_or(&conversation.typed);
        let run = self.rule_run(&conversation.vars, player, typed);
        let step = self.definition.step(&conversation.step)?;
        let place = || format!("step '{}'", step.name);
        let remove_buttons = Response::immediate(Action::RemoveButtons {
            interaction_token: press.token.clone(),
        });
        let Some(answer) = pick(&run, step, pressed).with_context(place)? else {
            if let Some(typed) = step.typed.as_ref().filter(|_| pressed == TYPED) {
                let text = shown(&run, &typed.no_match).with_context(place)?;
                return Ok(vec![message(text, Vec::new(), conversation.to)]);
            }
            let mut responses = vec![note(press, DEAD_BUTTON), remove_buttons];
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

    fn time_out(&mut self, turn: &str) -> anyhow::Result<Vec<Response>> {
        let Some(mut conversation) = self.at_turn(turn).cloned() else {
            return Ok(Vec::new());
        };
        let step = self.definition.step(&conversation.step)?;
        let timeout = step.timeout.as_ref().context("the step has no timeout")?;
        conversation.step.clone_from(&timeout.goto);
        conversation.typed.clear();
        let run = self.rule_run(&conversation.vars, conversation.player, "");
        self.enter(run, conversation)
    }

    fn enter(
        &mut self,
        mut run: RuleRun,
        conversation: Conversation,
    ) -> anyhow::Result<Vec<Response>> {
        let step = self.definition.step(&conversation.step)?;
        act(&mut run, &step.actions).with_context(|| format!("step '{}'", step.name))?;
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
            .with_context(|| format!("step '{}'", step.name))?;
        for response in &mut run.responses {
            if let Action::Message(message) = &mut response.action {
                message.to.clone_from(&conversation.to);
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
            run.responses.extend(kept.turn.map(cancel_timeout));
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
        for (index, choice) in step.choices.iter().enumerate() {
            if holds(run, &choice.answer)? {
                buttons.push(Button {
                    id: self.button_id(&format!("{turn}:{index}")),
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
        let goes_on = !buttons.is_empty() || step.timeout.is_some();
        let text = shown(run, &step.text)?;
        run.responses
            .push(message(text, buttons, Destination::Channel));
        start_timeout(run, step, turn)?;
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

    fn at_turn(&mut self, turn: &str) -> Option<&mut Conversation> {
        let turn: u64 = turn.parse().ok()?;
        self.conversations
            .iter_mut()
            .find(|conversation| conversation.turn == Some(turn))
    }

    fn destination(&self, press: &ButtonPress) -> Destination {
        match self.mode {
            ConversationMode::Shared | ConversationMode::PlayerPublic => Destination::Channel,
            ConversationMode::PlayerPrivate => private(press),
            ConversationMode::PlayerDirect => Destination::DirectMessages(press.user_id),
        }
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

fn start_timeout(run: &mut RuleRun, step: &Step, turn: u64) -> anyhow::Result<()> {
    let Some(timeout) = &step.timeout else {
        return Ok(());
    };
    run.act(&RuleAction::StartTimer {
        timer: turn.to_string(),
        seconds: timeout.seconds.clone(),
    })
}

fn pick<'a>(run: &RuleRun, step: &'a Step, pressed: &str) -> anyhow::Result<Option<&'a Answer>> {
    let choice = pressed
        .parse()
        .ok()
        .and_then(|index: usize| step.choices.get(index))
        .map(|choice| &choice.answer);
    let typed = step.typed.iter().filter(|_| pressed == TYPED);
    for answer in choice
        .into_iter()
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
    message(text.to_string(), Vec::new(), private(press))
}

fn private(press: &ButtonPress) -> Destination {
    Destination::Private {
        interaction_token: press.token.clone(),
    }
}

fn cancel_timeout(turn: u64) -> Response {
    Response::immediate(Action::CancelTimer(turn.to_string()))
}

fn retry_timeout(timer: String) -> Response {
    Response::immediate(Action::StartTimer {
        timer,
        length: TIMEOUT_RETRY,
    })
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
    ) -> anyhow::Result<Vec<Response>> {
        let config: DialogueConfig =
            serde_json::from_value(config).context("reading the settings")?;
        let declarations = &self.definition.declarations;
        let settings = declarations.fill_settings(&config.settings)?;
        declarations.check_guild(&settings, guild)?;
        self.settings = Arc::new(settings);
        Ok(self.change_mode(config.mode))
    }

    fn activated(&mut self, active: bool) -> Vec<Response> {
        self.active = active;
        if !active {
            return Vec::new();
        }
        let mut responses = self.open();
        if self.mode != ConversationMode::Shared {
            responses.extend(self.restart_timeouts());
        }
        responses
    }

    fn timer_finished(&mut self, timer: &str) -> Vec<Response> {
        self.time_out(timer).unwrap_or_else(|e| {
            self.record(&e, None);
            vec![retry_timeout(timer.to_string())]
        })
    }

    fn button_pressed(&mut self, press: &ButtonPress) -> Vec<Response> {
        let Some(button) = press.button.strip_prefix(&self.button_id("")) else {
            return Vec::new();
        };
        let pressed = match (button, self.mode) {
            (START, ConversationMode::PlayerDirect) => self.invite(press),
            (START, ConversationMode::PlayerPublic | ConversationMode::PlayerPrivate)
            | (DIRECT_START, ConversationMode::PlayerDirect) => self.start(press),
            _ => self.answer(button, press),
        };
        pressed.unwrap_or_else(|e| {
            self.record(&e, press.text.clone());
            vec![note(press, "Something went wrong.")]
        })
    }
}
