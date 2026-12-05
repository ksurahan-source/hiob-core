use pyo3::{exceptions::PyValueError, prelude::*, types::PyDict};

fn complete<'p>(
    client: &Bound<'p, PyAny>,
    system: &str,
    user: &str,
    model: &str,
    temp: Option<f64>,
) -> PyResult<(String, i64, i64)> {
    let py = client.py();
    let extra = PyDict::new(py);
    extra.set_item("enable_thinking", false)?;
    let request = super::llm::_chat_kwargs(py, system, user, model, temp, Some(&extra), false)?;
    let response = client
        .getattr("chat")?
        .getattr("completions")?
        .call_method("create", (), Some(&request))?;
    let raw = response
        .getattr("choices")?
        .get_item(0)?
        .getattr("message")?
        .getattr("content")?;
    let raw = if raw.is_truthy()? {
        raw.extract()?
    } else {
        "{}".into()
    };
    let usage = super::completion::attr(&response, "usage")?;
    let (i, o) = usage
        .as_ref()
        .map(super::completion::_usage_tokens)
        .transpose()?
        .unwrap_or_default();
    Ok((raw, i, o))
}

pub fn repair_error(
    py: Python<'_>,
    message: &str,
    cause: PyErr,
    input: i64,
    output: i64,
) -> PyResult<PyErr> {
    let args = PyDict::new(py);
    args.set_item("tokens_in", input)?;
    args.set_item("tokens_out", output)?;
    let exc = py.import("hiob_core.llm_runtime")?.call_method(
        "JsonRepairError",
        (message,),
        Some(&args),
    )?;
    let error = PyErr::from_value(exc);
    error.set_cause(py, Some(cause));
    Ok(error)
}

pub const REPAIR_USER:&str="Repair this malformed JSON object so json.loads can parse it. Preserve Korean text and field names exactly where possible.\n\n";

#[pyfunction(signature=(client,*,model,raw,tokens_in,tokens_out))]
fn _qwen_repair_result<'p>(
    client: &Bound<'p, PyAny>,
    model: &str,
    raw: &str,
    tokens_in: i64,
    tokens_out: i64,
) -> PyResult<(Bound<'p, PyAny>, i64, i64)> {
    let py = client.py();
    let system="You repair malformed JSON. Return only one syntactically valid JSON object. Do not add markdown, explanation, comments, or fields not implied by the input.";
    let (raw, i, o) = complete(
        client,
        system,
        &format!("{REPAIR_USER}{raw}"),
        model,
        Some(0.),
    )?;
    let (i, o) = (i + tokens_in, o + tokens_out);
    match super::llm::_parse_json_object(py, Some(&raw), "Qwen JSON repair") {
        Ok(parsed) => Ok((parsed, i, o)),
        Err(err) if err.is_instance_of::<PyValueError>(py) => Err(repair_error(
            py,
            "Qwen JSON repair failed to return a valid JSON object",
            err,
            i,
            o,
        )?),
        Err(err) => Err(err),
    }
}

#[pyfunction(signature=(*,system,user,model,temperature))]
fn _qwen_json<'p>(
    py: Python<'p>,
    system: &str,
    user: &str,
    model: &str,
    temperature: Option<f64>,
) -> PyResult<(Bound<'p, PyAny>, i64, i64)> {
    let runtime = py.import("hiob_core.llm_runtime")?;
    let args = PyDict::new(py);
    args.set_item("purpose", "llm_json")?;
    args.set_item(
        "base_url",
        std::env::var("QWEN_OPENAI_BASE")
            .unwrap_or(runtime.getattr("_QWEN_OPENAI_BASE")?.extract()?),
    )?;
    let client = runtime.call_method("_provider_client", (model,), Some(&args))?;
    let (raw, i, o) = complete(&client, system, user, model, temperature)?;
    match super::llm::_parse_json_object(py, Some(&raw), "Qwen completion") {
        Ok(parsed) => Ok((parsed, i, o)),
        Err(err) if err.is_instance(py, &py.import("json")?.getattr("JSONDecodeError")?) => {
            _qwen_repair_result(&client, model, &raw, i, o)
        }
        Err(err) => Err(err),
    }
}
pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(_qwen_json, m)?)?;
    m.add_function(wrap_pyfunction!(_qwen_repair_result, m)?)?;
    Ok(())
}
