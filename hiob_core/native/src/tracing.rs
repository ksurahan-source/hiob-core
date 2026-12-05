use pyo3::{exceptions::PyException, prelude::*, types::PyDict};

#[pyfunction]
fn _langfuse(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    let runtime = py.import("hiob_core.llm_runtime")?;
    if runtime.getattr("_LANGFUSE_INIT_TRIED")?.is_truthy()? {
        return runtime.getattr("_LANGFUSE_CLIENT");
    }
    runtime.setattr("_LANGFUSE_INIT_TRIED", true)?;
    let (Ok(public), Ok(secret)) = (
        std::env::var("LANGFUSE_PUBLIC_KEY"),
        std::env::var("LANGFUSE_SECRET_KEY"),
    ) else {
        return Ok(py.None().into_bound(py));
    };
    if public.is_empty() || secret.is_empty() {
        return Ok(py.None().into_bound(py));
    }
    let args = PyDict::new(py);
    args.set_item("public_key", public)?;
    args.set_item("secret_key", secret)?;
    args.set_item(
        "host",
        std::env::var("LANGFUSE_HOST").unwrap_or_else(|_| "https://cloud.langfuse.com".to_owned()),
    )?;
    let result = py
        .import("langfuse")
        .and_then(|m| m.call_method("Langfuse", (), Some(&args)));
    let client = match result {
        Ok(client) => client,
        Err(e) if e.is_instance_of::<PyException>(py) => py.None().into_bound(py),
        Err(e) => return Err(e),
    };
    runtime.setattr("_LANGFUSE_CLIENT", &client)?;
    Ok(client)
}

#[pyfunction(signature=(*,trace_id,role,model,prompt,response,tokens_in,tokens_out,metadata=None))]
#[allow(clippy::too_many_arguments)]
fn langfuse_log<'p>(
    py: Python<'p>,
    trace_id: Option<&str>,
    role: &str,
    model: &str,
    prompt: &str,
    response: &str,
    tokens_in: i64,
    tokens_out: i64,
    metadata: Option<&Bound<'p, PyDict>>,
) -> PyResult<Option<String>> {
    let client = py
        .import("hiob_core.llm_runtime")?
        .call_method0("_langfuse")?;
    if !client.is_truthy()? {
        return Ok(trace_id.map(str::to_owned));
    }
    let send = || -> PyResult<Option<String>> {
        let args = PyDict::new(py);
        args.set_item("id", trace_id)?;
        args.set_item("name", format!("role:{role}"))?;
        args.set_item(
            "metadata",
            metadata.cloned().unwrap_or_else(|| PyDict::new(py)),
        )?;
        let trace = client.call_method("trace", (), Some(&args))?;
        let generation = PyDict::new(py);
        generation.set_item("name", role)?;
        generation.set_item("model", model)?;
        generation.set_item("input", prompt.chars().take(4000).collect::<String>())?;
        generation.set_item("output", response.chars().take(4000).collect::<String>())?;
        let usage = PyDict::new(py);
        usage.set_item("input", tokens_in)?;
        usage.set_item("output", tokens_out)?;
        generation.set_item("usage", usage)?;
        trace.call_method("generation", (), Some(&generation))?;
        trace.getattr("id")?.extract()
    };
    match send() {
        Err(e) if e.is_instance_of::<PyException>(py) => Ok(trace_id.map(str::to_owned)),
        other => other,
    }
}
pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(_langfuse, m)?)?;
    m.add_function(wrap_pyfunction!(langfuse_log, m)?)?;
    Ok(())
}
