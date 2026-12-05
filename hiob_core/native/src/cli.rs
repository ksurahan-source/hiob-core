use pyo3::{exceptions::PyException, prelude::*, types::PyDict};

#[pyfunction]
fn _claude_cli_command(py: Python<'_>) -> PyResult<Option<Vec<String>>> {
    let which = py.import("shutil")?.getattr("which")?;
    if let Some(path) = which.call1(("claude",))?.extract::<Option<String>>()? {
        return Ok(Some(vec![path]));
    }
    Ok(which
        .call1(("npx",))?
        .extract::<Option<String>>()?
        .map(|path| vec![path, "@anthropic-ai/claude-code".into()]))
}

#[pyfunction(signature=(command,*,system,user,model))]
fn _run_claude_cli<'p>(
    py: Python<'p>,
    command: Vec<String>,
    system: &str,
    user: &str,
    model: &str,
) -> PyResult<Option<(Bound<'p, PyAny>, usize, usize)>> {
    let full=format!("System Prompt:\n{system}\n\nUser Prompt:\n{user}\n\nReturn ONLY a single valid raw JSON object. Do not wrap it in markdown. No explanation.");
    let mut command = command;
    command.extend(
        [
            "--print",
            &full,
            "--tools",
            "",
            "--permission-mode",
            "dontAsk",
            "--model",
            super::llm::_claude_cli_model(model),
        ]
        .into_iter()
        .map(str::to_owned),
    );
    let env = py.import("os")?.getattr("environ")?.call_method0("copy")?;
    env.call_method1("pop", ("ANTHROPIC_API_KEY", py.None()))?;
    let args = PyDict::new(py);
    args.set_item("env", env)?;
    args.set_item("capture_output", true)?;
    args.set_item("text", true)?;
    args.set_item("timeout", 120)?;
    let run = || -> PyResult<Option<(Bound<'p, PyAny>, usize, usize)>> {
        let proc = py
            .import("subprocess")?
            .call_method("run", (command,), Some(&args))?;
        if proc.getattr("returncode")?.extract::<i32>()? != 0 {
            return Ok(None);
        }
        let stdout: String = proc.getattr("stdout")?.extract()?;
        let raw = super::llm::_strip_json_fence(&stdout);
        let result = super::llm::_parse_json_object(py, Some(raw), "Claude CLI")?;
        Ok(Some((
            result,
            (system.chars().count() + user.chars().count()) / 4,
            raw.chars().count() / 4,
        )))
    };
    match run() {
        Err(err) if err.is_instance_of::<PyException>(py) => Ok(None),
        other => other,
    }
}

#[pyfunction(signature=(*,system,user,model))]
fn _anthropic_cli_json<'p>(
    py: Python<'p>,
    system: &str,
    user: &str,
    model: &str,
) -> PyResult<Bound<'p, PyAny>> {
    let enabled = std::env::var("HIOB_LLM_CLI").unwrap_or_default();
    if !matches!(enabled.trim().to_lowercase().as_str(), "1" | "true" | "yes") {
        return Ok(py.None().into_bound(py));
    }
    let module = py.import("hiob_core.llm_runtime")?;
    let cmd = module.call_method0("_claude_cli_command")?;
    if cmd.is_none() {
        return Ok(cmd);
    }
    let args = PyDict::new(py);
    args.set_item("system", system)?;
    args.set_item("user", user)?;
    args.set_item("model", model)?;
    module.call_method("_run_claude_cli", (cmd,), Some(&args))
}
pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(_claude_cli_command, m)?)?;
    m.add_function(wrap_pyfunction!(_run_claude_cli, m)?)?;
    m.add_function(wrap_pyfunction!(_anthropic_cli_json, m)?)?;
    Ok(())
}
