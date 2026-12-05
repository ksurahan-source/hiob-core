use pyo3::{
    exceptions::{PyAttributeError, PyException},
    prelude::*,
    types::PyDict,
};

pub(crate) fn attr<'p>(v: &Bound<'p, PyAny>, name: &str) -> PyResult<Option<Bound<'p, PyAny>>> {
    match v.getattr(name) {
        Ok(value) => Ok(Some(value)),
        Err(err) if err.is_instance_of::<PyAttributeError>(v.py()) => Ok(None),
        Err(err) => Err(err),
    }
}

#[pyfunction]
pub(crate) fn _usage_tokens(usage: &Bound<'_, PyAny>) -> PyResult<(i64, i64)> {
    let count = |name| -> PyResult<i64> {
        if let Some(value) = attr(usage, name)? {
            if value.is_truthy()? {
                return usage
                    .py()
                    .import("builtins")?
                    .call_method1("int", (value,))?
                    .extract();
            }
        }
        Ok(0)
    };
    Ok((count("prompt_tokens")?, count("completion_tokens")?))
}

#[pyfunction]
fn _completion_result<'p>(response: &Bound<'p, PyAny>) -> PyResult<(Bound<'p, PyAny>, i64, i64)> {
    let raw = response
        .getattr("choices")?
        .get_item(0)?
        .getattr("message")?
        .getattr("content")?;
    let raw = if raw.is_truthy()? {
        raw.extract::<String>()?
    } else {
        "{}".into()
    };
    let usage = attr(response, "usage")?;
    let counts = usage
        .as_ref()
        .map(_usage_tokens)
        .transpose()?
        .unwrap_or_default();
    let result = super::llm::_parse_json_object(response.py(), Some(&raw), "OpenAI completion")?;
    Ok((result, counts.0, counts.1))
}

#[pyfunction]
fn _stream_chunk_content<'p>(chunk: &Bound<'p, PyAny>) -> PyResult<Option<Bound<'p, PyAny>>> {
    let choices = chunk.getattr("choices")?;
    if choices.is_truthy()? {
        let delta = choices.get_item(0)?.getattr("delta")?;
        if delta.is_truthy()? {
            return Ok(Some(delta.getattr("content")?));
        }
    }
    Ok(None)
}

fn emit(callback: &Bound<'_, PyAny>, raw: &str, last: f64) -> PyResult<f64> {
    let py = callback.py();
    let now: f64 = py.import("time")?.call_method0("monotonic")?.extract()?;
    if now - last < 0.6 {
        return Ok(last);
    }
    let offset = raw.char_indices().rev().nth(1999).map_or(0, |(idx, _)| idx);
    match callback.call1((&raw[offset..],)) {
        Err(err) if !err.is_instance_of::<PyException>(py) => Err(err),
        _ => Ok(now),
    }
}

#[pyfunction]
fn _emit_stream_partial(
    on_partial: &Bound<'_, PyAny>,
    raw_parts: Vec<String>,
    last_emit: f64,
) -> PyResult<f64> {
    emit(on_partial, &raw_parts.concat(), last_emit)
}

#[pyfunction(signature=(client,*,system,user,model,on_partial,temperature))]
fn _openai_stream_json<'p>(
    client: &Bound<'p, PyAny>,
    system: &str,
    user: &str,
    model: &str,
    on_partial: &Bound<'p, PyAny>,
    temperature: Option<f64>,
) -> PyResult<(Bound<'p, PyAny>, i64, i64)> {
    let py = client.py();
    let request = super::llm::_chat_kwargs(py, system, user, model, temperature, None, true)?;
    let stream = client
        .getattr("chat")?
        .getattr("completions")?
        .call_method("create", (), Some(&request))?;
    let mut raw = String::new();
    let mut last = 0.;
    let mut usage = (0, 0);
    for chunk in stream.try_iter()? {
        let chunk = chunk?;
        if let Some(content) = _stream_chunk_content(&chunk)? {
            if content.is_truthy()? {
                raw.push_str(&content.extract::<String>()?);
                last = emit(on_partial, &raw, last)?;
            }
        }
        if let Some(u) = attr(&chunk, "usage")? {
            if u.is_truthy()? {
                usage = _usage_tokens(&u)?;
            }
        }
    }
    let parsed = super::llm::_parse_json_object(py, Some(&raw), "OpenAI stream")?;
    Ok((parsed, usage.0, usage.1))
}

#[pyfunction(signature=(model,*,purpose,base_url=None))]
fn _provider_client<'p>(
    py: Python<'p>,
    model: &str,
    purpose: &str,
    base_url: Option<&str>,
) -> PyResult<Bound<'p, PyAny>> {
    let options = PyDict::new(py);
    options.set_item("purpose", purpose)?;
    let key = py.import("hiob_core.model_providers")?.call_method(
        "require_llm_api_key",
        (model,),
        Some(&options),
    )?;
    let args = PyDict::new(py);
    args.set_item("api_key", key)?;
    if let Some(url) = base_url {
        args.set_item("base_url", url)?;
    }
    py.import("hiob_core.llm_runtime")?
        .call_method("OpenAI", (), Some(&args))
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(_usage_tokens, m)?)?;
    m.add_function(wrap_pyfunction!(_completion_result, m)?)?;
    m.add_function(wrap_pyfunction!(_stream_chunk_content, m)?)?;
    m.add_function(wrap_pyfunction!(_emit_stream_partial, m)?)?;
    m.add_function(wrap_pyfunction!(_openai_stream_json, m)?)?;
    m.add_function(wrap_pyfunction!(_provider_client, m)?)?;
    Ok(())
}
