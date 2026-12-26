use super::command::{CommandField, known_fields};
use super::definition::{GameDefinition, MessageDetail, RuleAction, Slot};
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

type ScriptResult<T> = Result<T, Box<EvalAltResult>>;

fn failure(error: anyhow::Error) -> Box<EvalAltResult> {
    format!("{error:#}").into()
}

/// Why the code of a script cannot be saved.
#[derive(Debug, thiserror::Error)]
pub enum CodeProblem {
    #[error("the script is empty")]
    Empty,
    #[error("the script has more than {MAX_CODE_LENGTH} characters")]
    TooLong,
    #[error("the script has an error: {0}")]
    Syntax(String),
}

/// Checks the syntax of the code. What it reads and calls is only known when it runs.
pub fn check_code(code: &str) -> Result<(), CodeProblem> {
    if code.trim().is_empty() {
        return Err(CodeProblem::Empty);
    }
    if code.chars().count() > MAX_CODE_LENGTH {
        return Err(CodeProblem::TooLong);
    }
    catch_crash(|| script_engine().compile(code))
        .map_err(|e| CodeProblem::Syntax(e.to_string()))?
        .map(drop)
        .map_err(|e| CodeProblem::Syntax(e.to_string()))
}

thread_local! {
    static STANDARD: StandardPackage = StandardPackage::new();
    static RUNNING: Cell<bool> = const { Cell::new(false) };
}

/// Whether this thread is inside a script, where a panic only ends the script.
pub fn is_running() -> bool {
    RUNNING.get()
}

pub fn catch_crash<T>(work: impl FnOnce() -> T) -> anyhow::Result<T> {
    let outer = RUNNING.replace(true);
    let result = catch_unwind(AssertUnwindSafe(work));
    RUNNING.set(outer);
    result.map_err(|_| anyhow!("the script crashed"))
}

fn script_engine() -> Engine {
    let mut engine = Engine::new_raw();
    STANDARD.with(|standard| {
        standard.register_into_engine(&mut engine);
    });
    engine
        .set_max_call_levels(8)
        .set_max_expr_depths(32, 16)
        .set_max_variables(200)
        .set_max_functions(100)
        .set_max_string_size(MAX_TEXT_BYTES)
        .set_max_array_size(MAX_ITEMS)
        .set_max_map_size(MAX_ITEMS)
        // With fast operators, Rhai skips the operators registered below.
        .set_fast_operators(false)
        .disable_symbol("eval")
        // Values curried into a function do not count towards the sizes above.
        .disable_symbol("curry");
    register_values(&mut engine);
    register_text(&mut engine);
    register_numbers(&mut engine);
    engine
        .register_fn("sleep", |_: INT| no_sleep())
        .register_fn("sleep", |_: FLOAT| no_sleep());
    engine
}

/// Replaces Rhai's own "sleep", which blocks the thread.
fn no_sleep() -> ScriptResult<()> {
    Err("a script cannot sleep".into())
}

/// Gives scripts the values they cannot make: times, users, roles and channels.
fn register_values(engine: &mut Engine) {
    engine
        .register_type_with_name::<Value>("game value")
        .register_fn("==", |one: Value, other: Value| one == other)
        .register_fn("!=", |one: Value, other: Value| one != other)
        .register_fn("is_empty", |value: &mut Value| value.is_empty())
        .register_fn("to_string", |value: &mut Value| value.to_string())
        .register_fn("to_debug", |value: &mut Value| value.to_string());
}

fn register_text(engine: &mut Engine) {
    engine
        .register_fn("is_alphabetic", char::is_alphabetic)
        .register_fn("is_alphanumeric", char::is_alphanumeric)
        .register_fn("is_numeric", char::is_numeric)
        .register_fn("is_whitespace", char::is_whitespace)
        .register_fn("to_char", |code: INT| {
            u32::try_from(code)
                .ok()
                .and_then(char::from_u32)
                .ok_or_else(|| failure(anyhow!("{code} is not the number of a character")))
        })
        .register_fn("join", |items: Array, separator: &str| {
            join(&items, separator).map_err(failure)
        });

    // Rhai's own "replace" checks the size only after it made the text. Its own "pad" never
    // ends when the padding is empty text, and can miss that a list would become too long.
    engine
        .register_fn(
            "replace",
            |text: &mut ImmutableString, from: &str, to: &str| replace(text, from, to),
        )
        .register_fn(
            "replace",
            |text: &mut ImmutableString, from: &str, to: char| replace(text, from, &to.to_string()),
        )
        .register_fn(
            "replace",
            |text: &mut ImmutableString, from: char, to: &str| replace(text, &from.to_string(), to),
        )
        .register_fn(
            "replace",
            |text: &mut ImmutableString, from: char, to: char| {
                replace(text, &from.to_string(), &to.to_string())
            },
        )
        .register_fn(
            "pad",
            |text: &mut ImmutableString, length: INT, padding: &str| pad(text, length, padding),
        )
        .register_fn("pad", pad_list);
}

fn check_text_size(bytes: usize) -> anyhow::Result<()> {
    ensure!(
        bytes <= MAX_TEXT_BYTES,
        "the text takes more than {MAX_TEXT_BYTES} bytes"
    );
    Ok(())
}

fn join(items: &Array, separator: &str) -> anyhow::Result<String> {
    check_text_size(separator.len() * items.len().saturating_sub(1))?;
    let items: Vec<String> = items.iter().map(shown).collect::<anyhow::Result<_>>()?;
    Ok(items.join(separator))
}

fn replace(text: &mut ImmutableString, from: &str, to: &str) -> ScriptResult<()> {
    let kept = text.len() - text.matches(from).map(str::len).sum::<usize>();
    check_text_size(kept + text.matches(from).count() * to.len()).map_err(failure)?;
    *text = text.replace(from, to).into();
    Ok(())
}

fn pad(text: &mut ImmutableString, length: INT, padding: &str) -> ScriptResult<()> {
    if padding.is_empty() {
        return Err("the padding is empty".into());
    }
    let missing = usize::try_from(length)
        .unwrap_or_default()
        .saturating_sub(text.chars().count());
    check_text_size(missing).map_err(failure)?;
    let padded = text.chars().chain(padding.chars().cycle().take(missing));
    *text = padded.collect::<String>().into();
    Ok(())
}

fn pad_list(items: &mut Array, length: INT, item: Dynamic) -> ScriptResult<()> {
    let length = usize::try_from(length).unwrap_or_default();
    if length > MAX_ITEMS || item.is_array() || item.is_map() || item.is_blob() {
        return Err(failure(anyhow!(
            "a list can only be padded with single values, up to {MAX_ITEMS} items"
        )));
    }
    if length > items.len() {
        items.resize(length, item);
    }
    Ok(())
}

fn register_numbers(engine: &mut Engine) {
    // Rhai drops the remainder when both numbers are whole. Games do not tell whole numbers
    // apart, so half of a var would be exact or not depending on its value.
    engine
        .register_fn("/", |left: INT, right: INT| {
            divide(left as FLOAT, right as FLOAT)
        })
        .register_fn("/", |left: INT, right: FLOAT| divide(left as FLOAT, right))
        .register_fn("/", |left: FLOAT, right: INT| divide(left, right as FLOAT))
        .register_fn("/", divide)
        .register_fn("/=", |left: &mut Dynamic, right: Dynamic| {
            let number = |value: &Dynamic| from_dynamic(value)?.number();
            let (from, by) = (number(left), number(&right));
            *left = divide(from.map_err(failure)?, by.map_err(failure)?)?;
            Ok::<_, Box<EvalAltResult>>(())
        })
        .register_fn("random", |from: INT, to: INT| {
            if from > to {
                return Err(failure(anyhow!("{from} is more than {to}")));
            }
            Ok(rand::random_range(from..=to))
        });

    // For Rhai nothing is more or less than an infinite number, which the seconds since an
    // empty time are.
    register_comparison(engine, "<", FLOAT::lt);
    register_comparison(engine, "<=", FLOAT::le);
    register_comparison(engine, ">", FLOAT::gt);
    register_comparison(engine, ">=", FLOAT::ge);
}

fn register_comparison(engine: &mut Engine, sign: &str, holds: fn(&FLOAT, &FLOAT) -> bool) {
    engine
        .register_fn(sign, move |left: FLOAT, right: FLOAT| holds(&left, &right))
        .register_fn(sign, move |left: FLOAT, right: INT| {
            holds(&left, &(right as FLOAT))
        })
        .register_fn(sign, move |left: INT, right: FLOAT| {
            holds(&(left as FLOAT), &right)
        });
}

fn divide(left: FLOAT, right: FLOAT) -> ScriptResult<Dynamic> {
    if right == 0.0 {
        return Err("a number is divided by zero".into());
    }
    Ok(number(left / right))
}

/// Rhai counts and indexes only with its whole number type.
fn number(number: f64) -> Dynamic {
    const MAX_EXACT: f64 = 9_007_199_254_740_992.0;
    if number.fract() == 0.0 && number.abs() <= MAX_EXACT {
        Dynamic::from(number as INT)
    } else {
        Dynamic::from(number)
    }
}

fn to_dynamic(value: Value) -> Dynamic {
    match value {
        Value::Text(text) => Dynamic::from(text),
        Value::Playlist(name) => Dynamic::from(name.unwrap_or_default()),
        Value::Number(value) => number(value),
        Value::YesNo(yes) => Dynamic::from(yes),
        Value::List(items) => {
            Dynamic::from_array(items.into_iter().map(to_dynamic).collect::<Array>())
        }
        Value::Time(_) | Value::User(_) | Value::Role(_) | Value::Channel(_) => {
            Dynamic::from(value)
        }
    }
}

fn from_dynamic(value: &Dynamic) -> anyhow::Result<Value> {
    if let Ok(text) = value.as_immutable_string_ref() {
        Ok(Value::Text(text.to_string()))
    } else if let Ok(character) = value.as_char() {
        Ok(Value::Text(character.to_string()))
    } else if let Ok(whole) = value.as_int() {
        Ok(Value::Number(whole as f64))
    } else if let Ok(number) = value.as_float() {
        ensure!(!number.is_nan(), "the number has no value");
        Ok(Value::Number(number))
    } else if let Ok(yes) = value.as_bool() {
        Ok(Value::YesNo(yes))
    } else if let Ok(items) = value.as_array_ref() {
        items
            .iter()
            .map(|item| {
                ensure!(!item.is_array(), "a list cannot hold a list");
                from_dynamic(item)
            })
            .collect::<anyhow::Result<_>>()
            .map(Value::List)
    } else if let Some(value) = value.read_lock::<Value>() {
        Ok(value.clone())
    } else if value.is_unit() {
        bail!("there is no value")
    } else {
        bail!("{} is not a game value", value.type_name())
    }
}

/// Checks that a script's value has the type. A playlist is text to a script.
fn typed(value: Value, ty: &Type) -> anyhow::Result<Value> {
    Ok(match (ty, value) {
        (Type::Playlist, Value::Text(name)) => {
            Value::Playlist(Some(name).filter(|name| !name.trim().is_empty()))
        }
        (Type::List(item), Value::List(items)) => {
            let items = items.into_iter().map(|value| typed(value, item));
            Value::List(items.collect::<anyhow::Result<_>>()?)
        }
        (ty, value) => {
            if !(ty.is_number() && matches!(value, Value::Number(_))) {
                ty.to_json(&value)?;
            }
            value
        }
    })
}

/// The value as message text.
fn shown(value: &Dynamic) -> anyhow::Result<String> {
    let value = from_dynamic(value)?;
    if let Value::Number(number) = value {
        finite(number)?;
    }
    Ok(value.to_string())
}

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
            .and_then(|value| typed(value, run.game.var_type(name)?))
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
                let action = row_action(&self.game, name, args)?;
                if let Some(what) = action.needs_message() {
                    self.needs_message(what)?;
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
    game: &GameDefinition,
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
            let value = value(1, game.var_type(&var)?)?;
            RuleAction::Set { var, value }
        }
        "increase" => RuleAction::Increase {
            var: text(0)?,
            by: value(1, &Type::Number)?,
        },
        "add" => {
            let var = text(0)?;
            let value = value(1, game.item_type(&var)?)?;
            RuleAction::Add { var, value }
        }
        "remove" => {
            let var = text(0)?;
            let value = value(1, game.item_type(&var)?)?;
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
