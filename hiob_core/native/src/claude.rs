use super::{
    completion::attr,
    llm::_parse_json_object,
    qwen::{repair_error, REPAIR_USER},
};
use pyo3::{
    exceptions::{PyException, PyRuntimeError, PyValueError},
    prelude::*,
    types::{PyDict, PyList},
};

type Answer<'p> = (Bound<'p, PyAny>, i64, i64);
fn client<'p>(py: Python<'p>, model: &str, vision: bool) -> PyResult<Bound<'p, PyAny>> {
    let make = py
        .import("builtins")?
        .call_method1("__import__", ("anthropic",))
        .and_then(|m| m.getattr("Anthropic"))
        .map_err(|e| {
            if !e.is_instance_of::<PyException>(py) {
                return e;
            }
            let err = PyRuntimeError::new_err("anthropic package is required for Claude models");
            err.set_cause(py, Some(e));
            err
        })?;
    let purpose = if vision {
        "llm_vision_json"
    } else {
        "llm_json"
    };
    let keyargs = PyDict::new(py);
    keyargs.set_item("purpose", purpose)?;
    let key = py.import("hiob_core.model_providers")?.call_method(
        "require_llm_api_key",
        (model,),
        Some(&keyargs),
    )?;
    let options = PyDict::new(py);
    let builtins = py.import("builtins")?;
    options.set_item(
        "timeout",
        builtins.call_method1(
            "float",
            (std::env::var("ANTHROPIC_TIMEOUT_S").unwrap_or_else(|_| "300".into()),),
        )?,
    )?;
    options.set_item(
        "max_retries",
        builtins.call_method1(
            "int",
            (std::env::var("ANTHROPIC_MAX_RETRIES").unwrap_or_else(|_| "1".into()),),
        )?,
    )?;
    let args = PyDict::new(py);
    args.set_item("api_key", key)?;
    if vision {
        return make
            .call((), Some(&args))?
            .call_method("with_options", (), Some(&options));
    }
    args.update(options.as_mapping())?;
    make.call((), Some(&args))
}

fn message(
    client: &Bound<'_, PyAny>,
    model: &str,
    system: &str,
    content: &Bound<'_, PyAny>,
    temperature: Option<f64>,
) -> PyResult<(String, i64, i64)> {
    let py = client.py();
    let args = PyDict::new(py);
    args.set_item("model", model)?;
    let max = std::env::var("ANTHROPIC_MAX_TOKENS").unwrap_or_else(|_| "16000".into());
    args.set_item(
        "max_tokens",
        py.import("builtins")?.call_method1("int", (max,))?,
    )?;
    args.set_item("system", system)?;
    let msg = PyDict::new(py);
    msg.set_item("role", "user")?;
    msg.set_item("content", content)?;
    args.set_item("messages", PyList::new(py, [msg])?)?;
    if let Some(t) = temperature {
        args.set_item("temperature", t)?;
    }
    let response = client
        .getattr("messages")?
        .call_method("create", (), Some(&args))?;
    let mut raw = String::new();
    for block in response.getattr("content")?.try_iter()? {
        let block = block?;
        if attr(&block, "type")?
            .is_some_and(|v| v.extract::<String>().ok().as_deref() == Some("text"))
        {
            if let Some(text) = attr(&block, "text")? {
                raw.push_str(&text.extract::<String>()?);
            }
        }
    }
    let usage = attr(&response, "usage")?;
    let count = |name| -> PyResult<i64> {
        if let Some(u) = &usage {
            if let Some(n) = attr(u, name)? {
                if n.is_truthy()? {
                    return py.import("builtins")?.call_method1("int", (n,))?.extract();
                }
            }
        }
        Ok(0)
    };
    Ok((raw, count("input_tokens")?, count("output_tokens")?))
}

#[pyfunction(signature=(client,*,model,raw))]
fn _anthropic_repair_json_text<'p>(
    client: &Bound<'p, PyAny>,
    model: &str,
    raw: &str,
) -> PyResult<Answer<'p>> {
    repair(client, model, raw, 0, 0)
}

fn repair<'p>(
    client: &Bound<'p, PyAny>,
    model: &str,
    raw: &str,
    input: i64,
    output: i64,
) -> PyResult<Answer<'p>> {
    let py = client.py();
    let system="You repair malformed JSON. Return only one syntactically valid JSON object. Do not add markdown, explanation, comments, or fields that are not implied by the input.";
    let content = format!("{REPAIR_USER}{raw}").into_pyobject(py)?;
    let (raw, i, o) = message(client, model, system, content.as_any(), Some(0.))?;
    let (i, o) = (input + i, output + o);
    match _parse_json_object(py, Some(&raw), "Claude JSON repair") {
        Ok(object) => Ok((object, i, o)),
        Err(err) if err.is_instance_of::<PyValueError>(py) => Err(repair_error(
            py,
            "Claude JSON repair failed to return a valid JSON object",
            err,
            i,
            o,
        )?),
        Err(other) => Err(other),
    }
}

fn answer<'p>(
    client: &Bound<'p, PyAny>,
    model: &str,
    system: &str,
    content: &Bound<'p, PyAny>,
    temp: Option<f64>,
    source: &str,
) -> PyResult<Answer<'p>> {
    let py = client.py();
    let system =
        format!("{system}\n\nReturn only one valid JSON object. Do not wrap it in markdown.");
    let (raw, i, o) = message(client, model, &system, content, temp)?;
    match _parse_json_object(py, Some(&raw), source) {
        Ok(parsed) => Ok((parsed, i, o)),
        Err(err) if err.is_instance(py, &py.import("json")?.getattr("JSONDecodeError")?) => {
            repair(client, model, &raw, i, o)
        }
        Err(other) => Err(other),
    }
}

#[pyfunction(signature=(*,system,user,model,temperature=None))]
fn _anthropic_json<'p>(
    py: Python<'p>,
    system: &str,
    user: &str,
    model: &str,
    temperature: Option<f64>,
) -> PyResult<Bound<'p, PyAny>> {
    let args = PyDict::new(py);
    args.set_item("model", model)?;
    args.set_item("system", system)?;
    args.set_item("user", user)?;
    let cli =
        py.import("hiob_core.llm_runtime")?
            .call_method("_anthropic_cli_json", (), Some(&args))?;
    if !cli.is_none() {
        return Ok(cli);
    }
    let client = client(py, model, false)?;
    Ok(answer(
        &client,
        model,
        system,
        user.into_pyobject(py)?.as_any(),
        temperature,
        "Claude completion",
    )?
    .into_pyobject(py)?
    .into_any())
}

#[pyfunction(signature=(*,system,user,image_urls,model))]
fn _anthropic_vision_json<'p>(
    py: Python<'p>,
    system: &str,
    user: &str,
    image_urls: Vec<String>,
    model: &str,
) -> PyResult<Answer<'p>> {
    let client = client(py, model, true)?;
    let content = PyList::empty(py);
    let text = PyDict::new(py);
    text.set_item("type", "text")?;
    text.set_item("text", user)?;
    content.append(text)?;
    for url in image_urls {
        let src = PyDict::new(py);
        src.set_item("type", "url")?;
        src.set_item("url", url)?;
        let item = PyDict::new(py);
        item.set_item("type", "image")?;
        item.set_item("source", src)?;
        content.append(item)?;
    }
    answer(
        &client,
        model,
        system,
        content.as_any(),
        None,
        "Claude vision",
    )
}
pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(_anthropic_json, m)?)?;
    m.add_function(wrap_pyfunction!(_anthropic_vision_json, m)?)?;
    m.add_function(wrap_pyfunction!(_anthropic_repair_json_text, m)?)?;
    Ok(())
}
