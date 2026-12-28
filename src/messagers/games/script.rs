use super::command::known_fields;
use super::definition::{GameDefinition, MessageDetail, RuleAction, Slot};
use super::evaluate::{Event, RuleRun, seconds_since};
use super::value::{Type, Value, finite};
use crate::messagers::Action;
use anyhow::{Context as _, anyhow, bail, ensure};
use rhai::packages::{Package as _, StandardPackage};
use rhai::{Array, Dynamic, Engine, EvalAltResult, FLOAT, INT, ImmutableString, Map, Scope};
use serde_json::{Map as JsonMap, Value as Json, json};
use std::any::TypeId;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How long all the scripts of one event, or of all the named values of a game, can run.
pub const MAX_RUNNING_TIME: Duration = Duration::from_millis(50);

/// How many scripts can wait for each other, each one reading the next as a named value.
const MAX_NESTED: usize = 3;

const MAX_CODE_LENGTH: usize = 10_000;

/// More than Discord's longest message takes.
const MAX_TEXT_BYTES: usize = 20_000;

const MAX_ITEMS: usize = 5_000;

/// How many actions one script can ask for.
const MAX_ACTIONS: usize = 100;

/// What an argument of an action's function becomes in the row action.
enum Argument {
    Name,
    Value(Type),
    /// A value for the var that the first argument names.
    VarValue,
    /// An item for the list var that the first argument names.
    VarItem,
}

struct ActionFunction {
    name: &'static str,
    arguments: &'static [(&'static str, Argument)],
    waits: bool,
}

const fn instant(
    name: &'static str,
    arguments: &'static [(&'static str, Argument)],
) -> ActionFunction {
    ActionFunction {
        name,
        arguments,
        waits: false,
    }
}

const fn waiting(
    name: &'static str,
    arguments: &'static [(&'static str, Argument)],
) -> ActionFunction {
    ActionFunction {
        waits: true,
        ..instant(name, arguments)
    }
}

const EMOJI: &[(&str, Argument)] = &[("emoji", Argument::Value(Type::Emoji))];

const ROLE_AND_USER: &[(&str, Argument)] = &[
    ("role", Argument::Value(Type::Role)),
    ("user", Argument::Value(Type::User)),
];

/// The functions that take the same fields as their row action, in the same order.
/// "send" and "command" are not here: braces in a script's text stay as they are.
const ACTION_FUNCTIONS: [ActionFunction; 13] = [
    waiting("react", EMOJI),
    waiting("unreact", EMOJI),
    waiting(
        "countdown",
        &[
            ("remaining", Argument::Value(Type::Number)),
            ("total", Argument::Value(Type::Number)),
        ],
    ),
    waiting("give_role", ROLE_AND_USER),
    waiting("remove_role", ROLE_AND_USER),
    instant(
        "set",
        &[("var", Argument::Name), ("value", Argument::VarValue)],
    ),
    instant(
        "increase",
        &[
            ("var", Argument::Name),
            ("by", Argument::Value(Type::Number)),
        ],
    ),
    instant(
        "add",
        &[("var", Argument::Name), ("value", Argument::VarItem)],
    ),
    instant(
        "remove",
        &[("var", Argument::Name), ("value", Argument::VarItem)],
    ),
    instant("reset", &[("var", Argument::Name)]),
    instant(
        "start_timer",
        &[
            ("timer", Argument::Name),
            ("seconds", Argument::Value(Type::Number)),
        ],
    ),
    instant("cancel_timer", &[("timer", Argument::Name)]),
    instant("deactivate", &[]),
];

type ScriptResult<T> = Result<T, Box<EvalAltResult>>;

fn failure(error: anyhow::Error) -> Box<EvalAltResult> {
    format!("{error:#}").into()
}

/// Checks the syntax of the code. What it reads and calls is only known when it runs.
pub fn check_code(code: &str) -> anyhow::Result<()> {
    ensure!(!code.trim().is_empty(), "the script is empty");
    ensure!(
        code.chars().count() <= MAX_CODE_LENGTH,
        "the script has more than {MAX_CODE_LENGTH} characters"
    );
    catch_crash(|| script_engine().compile(code))?
        .map(drop)
        .map_err(|e| anyhow!("the script has an error: {e}"))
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

/// The settings, vars or named values, which a script reads by name.
#[derive(Clone)]
struct Values {
    run: Rc<RefCell<RuleRun>>,
    slot: fn(String) -> Slot,
    /// What the script read, with the count of var changes at the time. A script often reads
    /// the same value again for each letter of a text.
    known: Rc<RefCell<HashMap<String, (usize, Dynamic)>>>,
}

impl Values {
    fn read(&self, name: &str) -> anyhow::Result<Dynamic> {
        let run = self.run.borrow();
        if let Some((changes, value)) = self.known.borrow().get(name)
            && *changes == run.var_changes
        {
            return Ok(value.clone());
        }
        let value = to_dynamic(run.read(&(self.slot)(name.to_string()), &Type::Text)?);
        let known = (run.var_changes, value.clone());
        self.known.borrow_mut().insert(name.to_string(), known);
        Ok(value)
    }

    /// Rhai calls this after each method call on a value, even when the method changed nothing.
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

/// The message details, which a script reads as properties of `message`.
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
        known: Rc::default(),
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
    for count in 1..=3 {
        register("send", vec![any; count]);
        register("command", vec![any; count]);
    }
    for ActionFunction {
        name,
        arguments,
        waits,
    } in ACTION_FUNCTIONS
    {
        for count in arguments.len()..=arguments.len() + usize::from(waits) {
            register(name, vec![any; count]);
        }
    }
    // Rhai prefers its own "remove", which takes text out of text, unless the types are exact.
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
    /// Works out a script that changes nothing.
    pub fn script_value(&self, code: &str, ty: &Type) -> anyhow::Result<Value> {
        let (result, _) = self.run_script(code, false)?;
        from_dynamic(&result)
            .and_then(|value| typed(value, ty))
            .context("the script's result")
    }

    /// Runs a script that can change vars and call actions.
    pub fn act_script(&mut self, code: &str) -> anyhow::Result<()> {
        let (_, done) = self.run_script(code, true)?;
        self.vars = done.vars;
        self.named = done.named;
        self.var_changes = done.var_changes;
        self.responses.extend(done.responses);
        Ok(())
    }

    fn run_script(&self, code: &str, acts: bool) -> anyhow::Result<(Dynamic, Self)> {
        ensure!(
            self.nested_scripts < MAX_NESTED,
            "more than {MAX_NESTED} scripts read each other"
        );
        // The time limit does not cover compiling the code.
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

    /// Runs the action that a script calls.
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
                let command = self.bot_command(&name, |field| {
                    let read = |value| typed(from_dynamic(value)?, &field.ty);
                    fields.get(field.name).map(read).transpose()
                })?;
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
    let function = ACTION_FUNCTIONS
        .iter()
        .find(|function| function.name == name)
        .context("there is no such action")?;
    let mut action = JsonMap::from_iter([("type".to_string(), json!(name))]);
    for ((field, argument), value) in function.arguments.iter().zip(args) {
        let in_place = || format!("'{field}'");
        let json = match argument {
            Argument::Name => {
                let name = shown(value).with_context(in_place)?;
                ensure!(!name.trim().is_empty(), "'{field}' is empty");
                Json::from(name)
            }
            Argument::Value(ty) => json!(slot(value, ty).with_context(in_place)?),
            Argument::VarValue => json!(slot(value, game.var_type(&shown(args[0])?)?)?),
            Argument::VarItem => json!(slot(value, game.item_type(&shown(args[0])?)?)?),
        };
        action.insert((*field).to_string(), json);
    }
    if let Some(delay) = delay_slot(args.get(function.arguments.len()))? {
        action.insert("delay".to_string(), json!(delay));
    }
    Ok(serde_json::from_value(Json::Object(action))?)
}
