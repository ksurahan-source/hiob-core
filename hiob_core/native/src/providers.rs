use pyo3::{
    exceptions::PyRuntimeError,
    prelude::*,
    types::{PyDict, PyTuple},
};
use std::env;
fn env_model(key: &str, default: &str) -> String {
    env::var(key)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default.into())
}
fn text(value: Option<&Bound<'_, PyAny>>) -> PyResult<String> {
    match value {
        Some(v) if v.is_truthy()? => Ok(v.str()?.to_string()),
        _ => Ok(String::new()),
    }
}
fn norm(
    m: &Bound<'_, PyModule>,
    value: Option<&Bound<'_, PyAny>>,
    aliases: &str,
    options: &str,
) -> PyResult<Option<String>> {
    let mut v = text(value)?.trim().to_lowercase().replace(' ', "");
    if options == "ASSET_ENGINES" {
        v = v.replace('-', "_");
    }
    if v.is_empty() {
        return Ok(None);
    }
    let v = m
        .getattr(aliases)?
        .call_method1("get", (&v, &v))?
        .extract::<String>()?;
    Ok(m.getattr(options)?.contains(&v)?.then_some(v))
}
fn selected<'p>(
    brief: Option<&Bound<'p, PyAny>>,
    fields: &[&str],
) -> PyResult<Option<Bound<'p, PyAny>>> {
    if let Some(d) = brief.and_then(|b| b.cast::<PyDict>().ok()) {
        for field in fields {
            if let Some(v) = d.get_item(*field)? {
                if v.is_truthy()? {
                    return Ok(Some(v));
                }
            }
        }
    }
    Ok(None)
}
#[pyfunction(pass_module,signature=(value))]
fn normalize_script_model(
    m: &Bound<'_, PyModule>,
    value: Option<&Bound<'_, PyAny>>,
) -> PyResult<Option<String>> {
    norm(m, value, "_SCRIPT_ALIASES", "SCRIPT_MODELS")
}
#[pyfunction(pass_module,signature=(brief))]
fn resolve_script_model(
    m: &Bound<'_, PyModule>,
    brief: Option<&Bound<'_, PyAny>>,
) -> PyResult<String> {
    Ok(normalize_script_model(
        m,
        selected(brief, &["script_model", "script_llm"])?.as_ref(),
    )?
    .unwrap_or(m.getattr("DEFAULT_SCRIPT_MODEL")?.extract()?))
}
#[pyfunction(pass_module,signature=(brief))]
fn script_model_id(m: &Bound<'_, PyModule>, brief: Option<&Bound<'_, PyAny>>) -> PyResult<String> {
    let id = resolve_script_model(m, brief)?;
    match id.as_str() {
        "claude" => Ok(env_model("CLAUDE_SCRIPT_MODEL", "claude-opus-4-8")),
        "qwen" => Ok(env_model("HIOB_QWEN_SCRIPT_MODEL", "qwen3.7-max")),
        _ => m
            .getattr("SCRIPT_MODELS")?
            .get_item(id)?
            .get_item("model")?
            .extract(),
    }
}
#[pyfunction(pass_module,signature=(value))]
fn normalize_interpret_model(
    m: &Bound<'_, PyModule>,
    value: Option<&Bound<'_, PyAny>>,
) -> PyResult<Option<String>> {
    norm(m, value, "_INTERPRET_ALIASES", "INTERPRET_MODELS")
}
#[pyfunction(pass_module,signature=(brief))]
fn resolve_interpret_model(
    m: &Bound<'_, PyModule>,
    brief: Option<&Bound<'_, PyAny>>,
) -> PyResult<String> {
    Ok(normalize_interpret_model(
        m,
        selected(brief, &["interpret_model", "interpret_llm"])?.as_ref(),
    )?
    .unwrap_or(m.getattr("DEFAULT_INTERPRET_MODEL")?.extract()?))
}
#[pyfunction(pass_module,signature=(brief))]
fn interpret_model_id(
    m: &Bound<'_, PyModule>,
    brief: Option<&Bound<'_, PyAny>>,
) -> PyResult<String> {
    m.getattr("INTERPRET_MODELS")?
        .get_item(resolve_interpret_model(m, brief)?)?
        .get_item("model")?
        .extract()
}
#[pyfunction(pass_module,signature=(value))]
fn normalize_asset_engine(
    m: &Bound<'_, PyModule>,
    value: Option<&Bound<'_, PyAny>>,
) -> PyResult<Option<String>> {
    norm(m, value, "_ENGINE_ALIASES", "ASSET_ENGINES")
}
#[pyfunction(pass_module,signature=(brief,style_mode=None))]
fn resolve_asset_engine(
    m: &Bound<'_, PyModule>,
    brief: Option<&Bound<'_, PyAny>>,
    style_mode: Option<&Bound<'_, PyAny>>,
) -> PyResult<String> {
    if let Some(engine) = normalize_asset_engine(
        m,
        selected(brief, &["asset_engine", "visual_engine", "video_provider"])?.as_ref(),
    )? {
        return Ok(engine);
    }
    m.getattr("STYLE_DEFAULT_ENGINE")?
        .call_method1(
            "get",
            (text(style_mode)?, m.getattr("DEFAULT_ASSET_ENGINE")?),
        )?
        .extract()
}
fn property(m: &Bound<'_, PyModule>, engine_id: &str, key: &str) -> PyResult<Option<String>> {
    let row = m
        .getattr("ASSET_ENGINES")?
        .call_method1("get", (engine_id,))?;
    if row.is_none() {
        Ok(None)
    } else {
        row.call_method1("get", (key,))?.extract()
    }
}
#[pyfunction(pass_module)]
fn engine_is_live(m: &Bound<'_, PyModule>, engine_id: &str) -> PyResult<bool> {
    Ok(property(m, engine_id, "status")?.as_deref() == Some("live")
        && property(m, engine_id, "env")?
            .is_some_and(|key| env::var(key).is_ok_and(|s| !s.is_empty())))
}
#[pyfunction(pass_module)]
fn engine_produces_video(m: &Bound<'_, PyModule>, engine_id: &str) -> PyResult<bool> {
    Ok(property(m, engine_id, "kind")?.as_deref() == Some("video"))
}
fn names(model: &str) -> &'static [&'static str] {
    let m = model.trim().to_lowercase();
    if m.starts_with("claude") {
        &["ANTHROPIC_API_KEY"]
    } else if m.starts_with("qwen") {
        &["DASHSCOPE_API_KEY"]
    } else if m.starts_with("gemini") {
        &["GEMINI_API_KEY", "GOOGLE_API_KEY"]
    } else {
        &["OPENAI_API_KEY"]
    }
}
#[pyfunction]
fn env_names_for_llm_model<'p>(py: Python<'p>, model: &str) -> PyResult<Bound<'p, PyTuple>> {
    PyTuple::new(py, names(model))
}
fn credential(model: &str) -> Option<String> {
    names(model).iter().find_map(|key| {
        env::var(key)
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    })
}
#[pyfunction]
fn llm_api_key_present(model: &str) -> bool {
    credential(model).is_some()
}
#[pyfunction(signature=(model,*,purpose="script_candidates"))]
fn require_llm_api_key(model: &str, purpose: &str) -> PyResult<String> {
    credential(model).ok_or_else(||{let keys=names(model);let primary=keys[0];let alts=keys.join(" / ");let label:String=model.chars().take(64).collect();let label=if label.is_empty(){"?"}else{&label};
    PyRuntimeError::new_err(format!("LLM_API_KEY_MISSING: {primary} is unset or empty (model={label}, purpose={purpose}). Modal secret `hiob-env` must set {alts} (non-empty). {primary} 미설정 또는 빈 값 — Modal 시크릿 hiob-env에 실제 키를 넣으세요. (No API key value is printed.)"))})
}
#[pyfunction(pass_module,signature=(brief=None))]
fn require_script_llm_credentials(
    m: &Bound<'_, PyModule>,
    brief: Option<&Bound<'_, PyAny>>,
) -> PyResult<String> {
    let id = script_model_id(m, brief)?;
    require_llm_api_key(&id, "script_candidates")?;
    Ok(id)
}
#[pymodule]
fn model_providers(m: &Bound<'_, PyModule>) -> PyResult<()> {
    let data = m
        .py()
        .import("json")?
        .call_method1("loads", (include_str!("../registry.json"),))?;
    let scripts = data.get_item("SCRIPT_MODELS")?;
    for (key, var) in [
        ("claude", "CLAUDE_SCRIPT_MODEL"),
        ("qwen", "HIOB_QWEN_SCRIPT_MODEL"),
    ] {
        let row = scripts.get_item(key)?;
        let default = row.get_item("model")?.extract::<String>()?;
        row.set_item("model", env_model(var, &default))?;
    }
    for (k, v) in data.cast::<PyDict>()?.iter() {
        m.add(k.extract::<String>()?, v)?;
    }
    macro_rules! exports {($($f:ident),*)=>{$(m.add_function(wrap_pyfunction!($f,m)?)?;)*};}
    exports!(
        normalize_script_model,
        resolve_script_model,
        script_model_id,
        normalize_interpret_model,
        resolve_interpret_model,
        interpret_model_id,
        normalize_asset_engine,
        resolve_asset_engine,
        engine_is_live,
        engine_produces_video,
        env_names_for_llm_model,
        llm_api_key_present,
        require_llm_api_key,
        require_script_llm_credentials
    );
    Ok(())
}
