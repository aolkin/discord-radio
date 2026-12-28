use super::command::{CommandField, known_fields};
use super::declarations::Declarations;
use super::definition::{MessageDetail, RuleAction, Slot};
use super::evaluate::{Event, RuleRun, seconds_since};
use super::script_engine::{
    catch_crash, failure, from_dynamic, number, script_engine, shown, to_dynamic, typed,
};
use super::value::{Type, Value};
use crate::messagers::Action;
use anyhow::{Context as _, anyhow, bail, ensure};
use rhai::{Dynamic, Engine, EvalAltResult, ImmutableString, Map, Scope};
use std::any::TypeId;
use std::cell::RefCell;
use std::ops::RangeInclusive;
use std::rc::Rc;
use std::time::Instant;

const MAX_NESTED: usize = 3;

/// How many actions one script can ask for.
const MAX_ACTIONS: usize = 100;

const ACTIONS: [(&str, RangeInclusive<usize>); 15] = [
    ("send", 1..=3),
    ("command", 1..=3),
    ("react", 1..=2),
    ("unreact", 1..=2),
    ("countdown", 2..=3),
    ("give_role", 2..=3),
    ("remove_role", 2..=3),
    ("set", 2..=2),
    ("increase", 2..=2),
    ("add", 2..=2),
    ("remove", 2..=2),
    ("reset", 1..=1),
    ("start_timer", 2..=2),
    ("cancel_timer", 1..=1),
    ("deactivate", 0..=0),
];

fn slot(value: &Dynamic, ty: &Type) -> anyhow::Result<Slot> {
    Ok(Slot::Value(ty.to_json(&typed(from_dynamic(value)?, ty)?)?))
}

fn delay_slot(value: Option<&&mut Dynamic>) -> anyhow::Result<Option<Slot>> {
    value.map(|value| slot(value, &Type::Number)).transpose()
}

#[derive(Clone)]
struct Values {
    run: Rc<RefCell<RuleRun>>,
    slot: fn(String) -> Slot,
}

impl Values {
    fn read(&self, name: &str) -> anyhow::Result<Dynamic> {
        let slot = (self.slot)(name.to_string());
        self.run.borrow().read(&slot, &Type::Text).map(to_dynamic)
    }

    fn write(&self, name: &str, value: &Dynamic) -> anyhow::Result<()> {
        if same(&self.read(name)?, value) {
            return Ok(());
        }
        let slot = (self.slot)(name.to_string());
        let mut run = self.run.borrow_mut();
        ensure!(
            matches!(slot, Slot::Var(_)),
            "'{name}' is not a var, so a script cannot change it"
        );
        ensure!(run.script_acts, "only an action can change '{name}'");
        let value = from_dynamic(value)
            .and_then(|value| typed(value, run.declarations.var_type(name)?))
            .with_context(|| slot.to_string())?;
        run.write(name, &value)
    }
}

fn same(one: &Dynamic, other: &Dynamic) -> bool {
    if let (Ok(one), Ok(other)) = (one.as_array_ref(), other.as_array_ref()) {
        return one.len() == other.len() && one.iter().zip(&*other).all(|(a, b)| same(a, b));
    }
    if let (Ok(one), Ok(other)) = (
        one.as_immutable_string_ref(),
        other.as_immutable_string_ref(),
    ) {
        return *one == *other;
    }
    matches!((from_dynamic(one), from_dynamic(other)), (Ok(one), Ok(other)) if one == other)
}

#[derive(Clone)]
struct Message(Rc<RefCell<RuleRun>>);

fn register_reads(engine: &mut Engine, run: &Rc<RefCell<RuleRun>>) {
    engine
        .register_type_with_name::<Values>("game values")
        .register_type_with_name::<Message>("message")
        .register_indexer_get(|values: &mut Values, name: &str| values.read(name).map_err(failure))
        .register_indexer_set(|values: &mut Values, name: &str, value: Dynamic| {
            values.write(name, &value).map_err(failure)
        });
    for (property, detail) in [
        ("text", MessageDetail::Text),
        ("author", MessageDetail::Author),
        ("mentions", MessageDetail::Mentions),
        ("replies_to_bot", MessageDetail::RepliesToBot),
    ] {
        engine.register_get(property, move |message: &mut Message| {
            let value = message.0.borrow().read_detail(detail);
            value.map(to_dynamic).map_err(failure)
        });
    }
    let now = run.borrow().now;
    engine
        .register_fn("now", move || Value::Time(Some(now)))
        .register_fn("seconds_since", move |time: Value| match time {
            Value::Time(time) => Ok(number(seconds_since(now, time))),
            value => Err(failure(anyhow!("'{value}' is not a time"))),
        });
}

fn scope(run: &Rc<RefCell<RuleRun>>) -> Scope<'static> {
    let values = |slot| Values {
        run: Rc::clone(run),
        slot,
    };
    let mut scope = Scope::new();
    scope
        .push("settings", values(Slot::Setting))
        .push("vars", values(Slot::Var))
        .push("named", values(Slot::Named))
        .push("message", Message(Rc::clone(run)));
    if let Event::SettingChanged(name) = &run.borrow().event {
        scope.push("changed_setting", name.clone());
    }
    scope
}

fn register_actions(engine: &mut Engine, run: &Rc<RefCell<RuleRun>>) {
    let mut register = |name: &'static str, types: Vec<TypeId>| {
        let run = Rc::clone(run);
        engine.register_raw_fn(name, types, move |_, args| {
            run.borrow_mut()
                .call(name, args)
                .with_context(|| name.to_string())
                .map_err(failure)
        });
    };
    let any = TypeId::of::<Dynamic>();
    for (name, counts) in ACTIONS {
        for count in counts {
            register(name, vec![any; count]);
        }
    }
    let text = TypeId::of::<ImmutableString>();
    register("remove", vec![text, text]);
    register("remove", vec![text, TypeId::of::<char>()]);
}

fn problem(error: &EvalAltResult) -> String {
    if let EvalAltResult::ErrorTerminated(_, place) = error.unwrap_inner() {
        return format!("the script took too long ({place})");
    }
    let text = error.to_string();
    text.strip_prefix("Runtime error: ")
        .map_or(text.clone(), str::to_string)
}

impl RuleRun {
    pub fn script_value(&self, code: &str, ty: &Type) -> anyhow::Result<Value> {
        let (result, _) = self.run_script(code, false)?;
        from_dynamic(&result)
            .and_then(|value| typed(value, ty))
            .context("the script's result")
    }

    pub fn act_script(&mut self, code: &str) -> anyhow::Result<()> {
        let (_, done) = self.run_script(code, true)?;
        self.vars = done.vars;
        self.named = done.named;
        self.responses.extend(done.responses);
        Ok(())
    }

    fn run_script(&self, code: &str, acts: bool) -> anyhow::Result<(Dynamic, Self)> {
        ensure!(
            self.nested_scripts < MAX_NESTED,
            "more than {MAX_NESTED} scripts read each other"
        );
        ensure!(Instant::now() < self.deadline, "the scripts took too long");
        let mut run = self.clone();
        run.nested_scripts += 1;
        run.script_acts = acts;
        run.responses.clear();
        let run = Rc::new(RefCell::new(run));
        let deadline = self.deadline;
        let work = || {
            let mut engine = script_engine();
            register_reads(&mut engine, &run);
            if acts {
                register_actions(&mut engine, &run);
            }
            engine.on_progress(move |_| (Instant::now() >= deadline).then_some(Dynamic::UNIT));
            let script = engine.compile(code)?;
            engine.eval_ast_with_scope::<Dynamic>(&mut scope(&run), &script)
        };
        let result = catch_crash(work)?.map_err(|e| anyhow!(problem(&e)))?;
        let done = run.borrow().clone();
        Ok((result, done))
    }

    fn call(&mut self, name: &str, args: &[&mut Dynamic]) -> anyhow::Result<()> {
        ensure!(
            self.responses.len() < MAX_ACTIONS,
            "a script can run at most {MAX_ACTIONS} actions"
        );
        match name {
            "send" => {
                let reply = args
                    .get(1)
                    .map_or(Ok(false), |reply| from_dynamic(reply)?.yes_no())?;
                if reply {
                    self.needs_message("a reply")?;
                }
                self.send(shown(args[0])?, reply, delay_slot(args.get(2))?.as_ref())
            }
            "command" => {
                let name = shown(args[0])?;
                let fields = match args.get(1) {
                    Some(fields) => fields
                        .as_map_ref()
                        .map_err(|kind| anyhow!("the fields are {kind}, not #{{name: value}}"))?
                        .clone(),
                    None => Map::new(),
                };
                known_fields(&name, fields.keys().map(|field| field.as_str()))?;
                let read = |field: &CommandField| {
                    let read = |value| typed(from_dynamic(value)?, &field.ty);
                    fields.get(field.name).map(read).transpose()
                };
                let command = self
                    .bot_command(&name, read)
                    .with_context(|| format!("bot command '{name}'"))?;
                self.respond(Action::Command(command), delay_slot(args.get(2))?.as_ref())
            }
            _ => {
                let action = row_action(&self.declarations, name, args)?;
                if let Some(what) = action.needs_message() {
                    self.needs_message(what)?;
                }
                if matches!(self.event, Event::DialogueTurn { .. }) {
                    action.check_for_dialogue()?;
                }
                self.act(&action)
            }
        }
    }

    fn needs_message(&self, what: &str) -> anyhow::Result<()> {
        ensure!(
            matches!(self.event, Event::Message(_)),
            "{what} needs a player's message"
        );
        Ok(())
    }
}

fn row_action(
    declarations: &Declarations,
    name: &str,
    args: &[&mut Dynamic],
) -> anyhow::Result<RuleAction> {
    let text = |index: usize| shown(args[index]);
    let value = |index: usize, ty: &Type| slot(args[index], ty);
    let delay = |index: usize| delay_slot(args.get(index));
    Ok(match name {
        "react" => RuleAction::React {
            emoji: value(0, &Type::Emoji)?,
            delay: delay(1)?,
        },
        "unreact" => RuleAction::Unreact {
            emoji: value(0, &Type::Emoji)?,
            delay: delay(1)?,
        },
        "countdown" => RuleAction::Countdown {
            remaining: value(0, &Type::Number)?,
            total: value(1, &Type::Number)?,
            delay: delay(2)?,
        },
        "give_role" => RuleAction::GiveRole {
            role: value(0, &Type::Role)?,
            user: value(1, &Type::User)?,
            delay: delay(2)?,
        },
        "remove_role" => RuleAction::RemoveRole {
            role: value(0, &Type::Role)?,
            user: value(1, &Type::User)?,
            delay: delay(2)?,
        },
        "set" => {
            let var = text(0)?;
            let value = value(1, declarations.var_type(&var)?)?;
            RuleAction::Set { var, value }
        }
        "increase" => RuleAction::Increase {
            var: text(0)?,
            by: value(1, &Type::Number)?,
        },
        "add" => {
            let var = text(0)?;
            let value = value(1, declarations.item_type(&var)?)?;
            RuleAction::Add { var, value }
        }
        "remove" => {
            let var = text(0)?;
            let value = value(1, declarations.item_type(&var)?)?;
            RuleAction::Remove { var, value }
        }
        "reset" => RuleAction::Reset { var: text(0)? },
        "start_timer" => RuleAction::StartTimer {
            timer: text(0)?,
            seconds: value(1, &Type::Number)?,
        },
        "cancel_timer" => RuleAction::CancelTimer { timer: text(0)? },
        "deactivate" => RuleAction::Deactivate {},
        _ => bail!("there is no such action"),
    })
}
