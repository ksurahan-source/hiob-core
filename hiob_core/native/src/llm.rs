use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList},
};
#[pyfunction]
fn estimate_cost_cents(model: &str, tokens_in: f64, tokens_out: f64) -> f64 {
    let rates = match model {
        "gpt-4o-mini" => (0.15, 0.60),
        "gpt-4o" => (2.50, 10.00),
        "gpt-4.1-mini" => (0.40, 1.60),
        "gpt-4.1" => (2.00, 8.00),
        "gpt-5-mini" => (0.25, 1.00),
        "gpt-5" => (3.00, 12.00),
        "gpt-5.5" => (1.50, 6.00),
        "o4-mini" => (0.30, 1.20),
        "claude-haiku-4-5" => (0.80, 4.00),
        "claude-sonnet-4-6" => (3.00, 15.00),
        "claude-opus-4-7" | "claude-opus-4-8" => (5.00, 25.00),
        _ => (1.00, 4.00),
    };
    (((tokens_in / 1_000_000.) * rates.0 + (tokens_out / 1_000_000.) * rates.1) * 100.).max(0.)
}
#[pyfunction(signature=(model,tokens_in,tokens_out))]
fn cost_line_item<'p>(
    py: Python<'p>,
    model: Option<&str>,
    tokens_in: Option<&Bound<'p, PyAny>>,
    tokens_out: Option<&Bound<'p, PyAny>>,
) -> PyResult<Bound<'p, PyDict>> {
    let integer = py.import("builtins")?.getattr("int")?;
    let units = |val: Option<&Bound<'p, PyAny>>| -> PyResult<i64> {
        match val {
            Some(v) if v.is_truthy()? => integer.call1((v,))?.extract(),
            _ => Ok(0),
        }
    };
    let i = units(tokens_in)?;
    let o = units(tokens_out)?;
    let m = model.unwrap_or("");
    let out = PyDict::new(py);
    out.set_item("model", m)?;
    out.set_item("tokens_in", i)?;
    out.set_item("tokens_out", o)?;
    out.set_item("est_cost", estimate_cost_cents(m, i as f64, o as f64))?;
    Ok(out)
}
#[pyfunction]
fn _is_claude_model(model: Option<&str>) -> bool {
    model.unwrap_or("").to_lowercase().starts_with("claude")
}
#[pyfunction]
pub(crate) fn _claude_cli_model(model: &str) -> &str {
    let key = model.to_lowercase();
    ["opus", "sonnet", "haiku"]
        .into_iter()
        .find(|f| key.contains(f))
        .unwrap_or(model)
}
#[pyfunction]
pub(crate) fn _strip_json_fence(raw_output: &str) -> &str {
    let t = raw_output.trim();
    let t = t
        .strip_prefix("```json")
        .or_else(|| t.strip_prefix("```"))
        .unwrap_or(t);
    t.strip_suffix("```").unwrap_or(t).trim()
}
#[pyfunction]
fn _parse_json_text<'p>(py: Python<'p>, raw: Option<&str>) -> PyResult<Bound<'p, PyAny>> {
    let raw = raw.filter(|r| !r.is_empty()).unwrap_or("{}").trim();
    let json = py.import("json")?;
    let loads = json.getattr("loads")?;
    let error = json.getattr("JSONDecodeError")?;
    let kw = PyDict::new(py);
    kw.set_item("strict", false)?;
    match loads.call1((raw,)) {
        Ok(v) => Ok(v),
        Err(err) if err.is_instance(py, &error) => {
            match loads.call((raw,), Some(&kw)) {
                Ok(v) => return Ok(v),
                Err(err) if !err.is_instance(py, &error) => return Err(err),
                Err(_) => (),
            }
            match (raw.find('{'), raw.rfind('}')) {
                (Some(s), Some(e)) if e > s => {
                    let snippet = &raw[s..=e];
                    match loads.call1((snippet,)) {
                        Err(err) if err.is_instance(py, &error) => {
                            loads.call((snippet,), Some(&kw))
                        }
                        res => res,
                    }
                }
                _ => Err(err),
            }
        }
        Err(other) => Err(other),
    }
}
#[pyfunction(signature=(value,*,source))]
fn _require_json_object<'p>(value: Bound<'p, PyAny>, source: &str) -> PyResult<Bound<'p, PyAny>> {
    if !value.is_instance_of::<PyDict>() {
        return Err(PyValueError::new_err(format!(
            "{source} returned JSON, but not a JSON object"
        )));
    }
    Ok(value)
}
#[pyfunction(signature=(raw,*,source))]
pub(crate) fn _parse_json_object<'p>(
    py: Python<'p>,
    raw: Option<&str>,
    source: &str,
) -> PyResult<Bound<'p, PyAny>> {
    _require_json_object(_parse_json_text(py, raw)?, source)
}
#[pyfunction]
fn _chat_messages<'p>(py: Python<'p>, system: &str, user: &str) -> PyResult<Bound<'p, PyList>> {
    let messages = PyList::empty(py);
    for (role, content) in [("system", system), ("user", user)] {
        let msg = PyDict::new(py);
        msg.set_item("role", role)?;
        msg.set_item("content", content)?;
        messages.append(msg)?;
    }
    Ok(messages)
}
#[pyfunction(signature=(*,system,user,model,temperature,extra_body=None,stream=false))]
pub(crate) fn _chat_kwargs<'p>(
    py: Python<'p>,
    system: &str,
    user: &str,
    model: &str,
    temperature: Option<f64>,
    extra_body: Option<&Bound<'p, PyDict>>,
    stream: bool,
) -> PyResult<Bound<'p, PyDict>> {
    let out = PyDict::new(py);
    let format = PyDict::new(py);
    format.set_item("type", "json_object")?;
    out.set_item("model", model)?;
    out.set_item("response_format", format)?;
    out.set_item("messages", _chat_messages(py, system, user)?)?;
    if let Some(t) = temperature {
        out.set_item("temperature", t)?;
    }
    if let Some(extra) = extra_body {
        out.set_item("extra_body", extra)?;
    }
    if stream {
        let options = PyDict::new(py);
        options.set_item("include_usage", true)?;
        out.set_item("stream_options", options)?;
        out.set_item("stream", true)?;
    }
    Ok(out)
}
#[pymodule]
fn _llm_support(m: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! fns {($($f:ident),*)=>{$(m.add_function(wrap_pyfunction!($f,m)?)?;)*};}
    fns!(
        estimate_cost_cents,
        cost_line_item,
        _is_claude_model,
        _claude_cli_model,
        _strip_json_fence,
        _parse_json_text,
        _parse_json_object,
        _require_json_object,
        _chat_messages,
        _chat_kwargs
    );
    crate::cache::sdk::register(m)?;
    crate::tracing::register(m)?;
    crate::cli::register(m)?;
    crate::qwen::register(m)?;
    crate::claude::register(m)?;
    crate::dispatch::register(m)?;
    crate::completion::register(m)?;
    crate::prompts::register(m)
}
