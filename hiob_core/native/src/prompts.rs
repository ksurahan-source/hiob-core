use pyo3::{exceptions::PyOSError, prelude::*, types::PyDict};
use std::path::{Path, PathBuf};

fn runtime(py: Python<'_>) -> PyResult<Bound<'_, PyModule>> {
    py.import("hiob_core.llm_runtime")
}

#[pyfunction]
fn _is_usable_dir(path: &Bound<'_, PyAny>) -> PyResult<bool> {
    match path.call_method0("is_dir") {
        Ok(value) => value.extract(),
        Err(err) if err.is_instance_of::<PyOSError>(path.py()) => Ok(false),
        Err(err) => Err(err),
    }
}

#[pyfunction]
fn _resolve_prompt_dir(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    let module = runtime(py)?;
    let path_type = py.import("pathlib")?.getattr("Path")?;
    let usable = module.getattr("_is_usable_dir")?;
    let default = Path::new("/root/prompts");
    let file: PathBuf = module.getattr("__file__")?.extract()?;
    let file = file.canonicalize()?;
    let explicit = std::env::var_os("HIOB_PROMPT_DIR").filter(|v| !v.is_empty());
    let candidates = explicit
        .map(PathBuf::from)
        .into_iter()
        .chain(std::iter::once(default.to_owned()))
        .chain(
            file.ancestors()
                .skip(1)
                .map(|p| p.join("apps/modal/prompts")),
        );
    for candidate in candidates {
        let path = path_type.call1((candidate,))?;
        if usable.call1((&path,))?.is_truthy()? {
            return Ok(path);
        }
    }
    path_type.call1((default,))
}

#[pyfunction]
fn load_prompt(py: Python<'_>, name: &str) -> PyResult<String> {
    let module = runtime(py)?;
    let cache = module.getattr("_PROMPT_CACHE")?.cast_into::<PyDict>()?;
    if let Some(value) = cache.get_item(name)? {
        return value.extract();
    }
    let path = module
        .getattr("_PROMPT_DIR")?
        .call_method1("joinpath", (format!("{name}.txt"),))?;
    let options = PyDict::new(py);
    options.set_item("encoding", "utf-8")?;
    let text = match path.call_method("read_text", (), Some(&options)) {
        Ok(s) => s.call_method0("strip")?.extract::<String>()?,
        Err(err) if err.is_instance_of::<PyOSError>(py) => String::new(),
        Err(err) => return Err(err),
    };
    cache.set_item(name, &text)?;
    Ok(text)
}

#[pyfunction(signature=(name,locale))]
fn load_localized_prompt(py: Python<'_>, name: &str, locale: Option<&str>) -> PyResult<String> {
    let load = runtime(py)?.getattr("load_prompt")?;
    let locale = locale.unwrap_or("").trim().to_lowercase();
    if !locale.is_empty() {
        let text: String = load.call1((format!("{name}_{locale}"),))?.extract()?;
        if !text.is_empty() {
            return Ok(text);
        }
    }
    load.call1((name,))?.extract()
}

#[pyfunction(signature=(role_row))]
fn resolve_model(
    py: Python<'_>,
    role_row: Option<&Bound<'_, PyDict>>,
) -> PyResult<(String, String)> {
    let mut tier = String::from("default");
    if let Some(row) = role_row {
        if let Some(attrs) = row.get_item("attributes")? {
            if let Ok(attrs) = attrs.cast::<PyDict>() {
                if let Some(pin) = attrs.get_item("model_override")? {
                    if pin.is_truthy()? {
                        return Ok((pin.str()?.to_string(), "override".into()));
                    }
                }
            }
        }
        let selected = row.get_item("model_tier")?;
        if selected
            .as_ref()
            .map(|v| v.is_truthy())
            .transpose()?
            .unwrap_or(false)
        {
            tier = selected.unwrap().call_method0("lower")?.extract()?;
        } else if let Some(legacy) = row.get_item("default_model")? {
            if legacy.is_truthy()? {
                return Ok((legacy.str()?.to_string(), "legacy".into()));
            }
        }
    }
    let tiers = runtime(py)?.getattr("TIER_ENV")?;
    let fallback = tiers.get_item("default")?;
    let (key, default): (String, String) =
        tiers.call_method1("get", (&tier, fallback))?.extract()?;
    Ok((std::env::var(key).unwrap_or(default), tier))
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(_is_usable_dir, m)?)?;
    m.add_function(wrap_pyfunction!(_resolve_prompt_dir, m)?)?;
    m.add_function(wrap_pyfunction!(load_prompt, m)?)?;
    m.add_function(wrap_pyfunction!(load_localized_prompt, m)?)?;
    m.add_function(wrap_pyfunction!(resolve_model, m)?)?;
    Ok(())
}
