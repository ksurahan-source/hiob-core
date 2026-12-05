use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
};

fn inputs<'p>(
    py: Python<'p>,
    system: &str,
    user: &str,
    model: &str,
    temperature: Option<f64>,
) -> PyResult<Bound<'p, PyDict>> {
    let args = PyDict::new(py);
    args.set_item("system", system)?;
    args.set_item("user", user)?;
    args.set_item("model", model)?;
    args.set_item("temperature", temperature)?;
    Ok(args)
}

#[pyfunction(signature=(*,system,user,model,on_partial=None,temperature=None))]
fn llm_json<'p>(
    py: Python<'p>,
    system: &str,
    user: &str,
    model: &str,
    on_partial: Option<&Bound<'p, PyAny>>,
    temperature: Option<f64>,
) -> PyResult<Bound<'p, PyAny>> {
    let args = inputs(py, system, user, model, temperature)?;
    let route = if model.to_lowercase().starts_with("claude") {
        "_anthropic_json"
    } else if model.starts_with("gemini") {
        "_gemini_json"
    } else if model.starts_with("qwen") {
        "_qwen_json"
    } else {
        args.set_item("on_partial", on_partial)?;
        "_openai_json"
    };
    py.import("hiob_core.llm_runtime")?
        .call_method(route, (), Some(&args))
}

fn client<'p>(
    runtime: &Bound<'p, PyModule>,
    model: &str,
    purpose: &str,
    url: Option<String>,
) -> PyResult<Bound<'p, PyAny>> {
    let options = PyDict::new(runtime.py());
    options.set_item("purpose", purpose)?;
    if let Some(url) = url {
        options.set_item("base_url", url)?;
    }
    runtime.call_method("_provider_client", (model,), Some(&options))
}

fn create<'p>(
    client: &Bound<'p, PyAny>,
    request: &Bound<'p, PyDict>,
) -> PyResult<Bound<'p, PyAny>> {
    client
        .getattr("chat")?
        .getattr("completions")?
        .call_method("create", (), Some(request))
}

#[pyfunction(signature=(*,system,user,model,on_partial,temperature))]
fn _openai_json<'p>(
    py: Python<'p>,
    system: &str,
    user: &str,
    model: &str,
    on_partial: Option<&Bound<'p, PyAny>>,
    temperature: Option<f64>,
) -> PyResult<Bound<'p, PyAny>> {
    let runtime = py.import("hiob_core.llm_runtime")?;
    let provider = client(&runtime, model, "llm_json", None)?;
    if let Some(cb) = on_partial {
        let args = inputs(py, system, user, model, temperature)?;
        args.set_item("on_partial", cb)?;
        return runtime.call_method("_openai_stream_json", (provider,), Some(&args));
    }
    let request = super::llm::_chat_kwargs(py, system, user, model, temperature, None, false)?;
    runtime.call_method1("_completion_result", (create(&provider, &request)?,))
}

#[pyfunction(signature=(*,system,user,model,temperature))]
fn _gemini_json<'p>(
    py: Python<'p>,
    system: &str,
    user: &str,
    model: &str,
    temperature: Option<f64>,
) -> PyResult<Bound<'p, PyAny>> {
    let runtime = py.import("hiob_core.llm_runtime")?;
    let provider = client(
        &runtime,
        model,
        "llm_json",
        Some(runtime.getattr("_GEMINI_OPENAI_BASE")?.extract()?),
    )?;
    let request = super::llm::_chat_kwargs(py, system, user, model, temperature, None, false)?;
    runtime.call_method1("_completion_result", (create(&provider, &request)?,))
}

#[pyfunction(signature=(*,system,user,image_urls,model="qwen3.7-plus"))]
fn llm_vision_json<'p>(
    py: Python<'p>,
    system: &str,
    user: &str,
    image_urls: Option<Vec<Option<String>>>,
    model: &str,
) -> PyResult<Bound<'p, PyAny>> {
    let runtime = py.import("hiob_core.llm_runtime")?;
    let urls: Vec<_> = image_urls
        .unwrap_or_default()
        .into_iter()
        .flatten()
        .filter(|url| !url.is_empty())
        .take(8)
        .collect();
    if model.to_lowercase().starts_with("claude") {
        let args = PyDict::new(py);
        args.set_item("system", system)?;
        args.set_item("user", user)?;
        args.set_item("model", model)?;
        args.set_item("image_urls", urls)?;
        return runtime.call_method("_anthropic_vision_json", (), Some(&args));
    }
    let qwen = model.starts_with("qwen");
    let url = if qwen {
        Some(
            std::env::var("QWEN_OPENAI_BASE")
                .unwrap_or(runtime.getattr("_QWEN_OPENAI_BASE")?.extract()?),
        )
    } else {
        None
    };
    let provider = client(&runtime, model, "llm_vision_json", url)?;
    let content = PyList::empty(py);
    let text = PyDict::new(py);
    text.set_item("type", "text")?;
    text.set_item("text", user)?;
    content.append(text)?;
    for url in urls {
        let image = PyDict::new(py);
        image.set_item("url", url)?;
        if !qwen {
            image.set_item("detail", "low")?;
        }
        let item = PyDict::new(py);
        item.set_item("type", "image_url")?;
        item.set_item("image_url", image)?;
        content.append(item)?;
    }
    let thinking = PyDict::new(py);
    thinking.set_item("enable_thinking", false)?;
    let request = super::llm::_chat_kwargs(
        py,
        system,
        user,
        model,
        None,
        qwen.then_some(&thinking),
        false,
    )?;
    request
        .get_item("messages")?
        .unwrap()
        .get_item(1)?
        .set_item("content", content)?;
    let resp = create(&provider, &request)?;
    let raw = resp
        .getattr("choices")?
        .get_item(0)?
        .getattr("message")?
        .getattr("content")?;
    let raw = if raw.is_truthy()? {
        raw.extract::<String>()?
    } else {
        "{}".into()
    };
    let usage = resp.getattr("usage")?;
    let counts = if usage.is_truthy()? {
        (
            usage.getattr("prompt_tokens")?,
            usage.getattr("completion_tokens")?,
        )
    } else {
        (
            0_i64.into_pyobject(py)?.into_any(),
            0_i64.into_pyobject(py)?.into_any(),
        )
    };
    let source = if qwen { "Qwen vision" } else { "OpenAI vision" };
    Ok((
        super::llm::_parse_json_object(py, Some(&raw), source)?,
        counts.0,
        counts.1,
    )
        .into_pyobject(py)?
        .into_any())
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(llm_json, m)?)?;
    m.add_function(wrap_pyfunction!(_openai_json, m)?)?;
    m.add_function(wrap_pyfunction!(_gemini_json, m)?)?;
    m.add_function(wrap_pyfunction!(llm_vision_json, m)?)?;
    Ok(())
}
