use super::value::{Type, Value, finite};
use anyhow::{anyhow, bail, ensure};
use rhai::packages::{Package as _, StandardPackage};
use rhai::{Array, Dynamic, Engine, EvalAltResult, FLOAT, INT, ImmutableString};
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

pub const MAX_RUNNING_TIME: Duration = Duration::from_millis(50);

const MAX_CODE_LENGTH: usize = 10_000;

const MAX_TEXT_BYTES: usize = 20_000;

const MAX_ITEMS: usize = 5_000;

type ScriptResult<T> = Result<T, Box<EvalAltResult>>;

pub fn failure(error: anyhow::Error) -> Box<EvalAltResult> {
    format!("{error:#}").into()
}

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

pub fn is_running() -> bool {
    RUNNING.get()
}

pub fn catch_crash<T>(work: impl FnOnce() -> T) -> anyhow::Result<T> {
    let outer = RUNNING.replace(true);
    let result = catch_unwind(AssertUnwindSafe(work));
    RUNNING.set(outer);
    result.map_err(|_| anyhow!("the script crashed"))
}

pub fn script_engine() -> Engine {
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
        .set_fast_operators(false)
        .disable_symbol("eval")
        .disable_symbol("curry");
    register_values(&mut engine);
    register_text(&mut engine);
    register_numbers(&mut engine);
    engine
        .register_fn("sleep", |_: INT| no_sleep())
        .register_fn("sleep", |_: FLOAT| no_sleep());
    engine
}

fn no_sleep() -> ScriptResult<()> {
    Err("a script cannot sleep".into())
}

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

pub fn number(number: f64) -> Dynamic {
    const MAX_EXACT: f64 = 9_007_199_254_740_992.0;
    if number.fract() == 0.0 && number.abs() <= MAX_EXACT {
        Dynamic::from(number as INT)
    } else {
        Dynamic::from(number)
    }
}

pub fn to_dynamic(value: Value) -> Dynamic {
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

pub fn from_dynamic(value: &Dynamic) -> anyhow::Result<Value> {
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

pub fn typed(value: Value, ty: &Type) -> anyhow::Result<Value> {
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

pub fn shown(value: &Dynamic) -> anyhow::Result<String> {
    let value = from_dynamic(value)?;
    if let Value::Number(number) = value {
        finite(number)?;
    }
    Ok(value.to_string())
}

#[cfg(test)]
mod tests;
