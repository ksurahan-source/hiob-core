use pyo3::{exceptions::PyAttributeError, prelude::*, types::PyList};
const REGISTRY: &[&str] = &[
    "normalize_script_model",
    "resolve_script_model",
    "script_model_id",
    "normalize_interpret_model",
    "resolve_interpret_model",
    "interpret_model_id",
    "normalize_asset_engine",
    "resolve_asset_engine",
    "engine_is_live",
    "engine_produces_video",
    "env_names_for_llm_model",
    "llm_api_key_present",
    "require_llm_api_key",
    "require_script_llm_credentials",
    "SCRIPT_MODELS",
    "INTERPRET_MODELS",
    "ASSET_ENGINES",
    "STYLE_DEFAULT_ENGINE",
    "DEFAULT_SCRIPT_MODEL",
    "DEFAULT_INTERPRET_MODEL",
    "DEFAULT_ASSET_ENGINE",
];
const RUNTIME: &[&str] = &[
    "load_prompt",
    "load_localized_prompt",
    "resolve_model",
    "estimate_cost_cents",
    "llm_json",
    "llm_vision_json",
    "llm_json_cached",
    "langfuse_log",
    "JsonRepairError",
];
const EXPORTS: &[&str] = &[
    "normalize_script_model",
    "resolve_script_model",
    "script_model_id",
    "normalize_interpret_model",
    "resolve_interpret_model",
    "interpret_model_id",
    "normalize_asset_engine",
    "resolve_asset_engine",
    "engine_is_live",
    "engine_produces_video",
    "SCRIPT_MODELS",
    "INTERPRET_MODELS",
    "ASSET_ENGINES",
    "STYLE_DEFAULT_ENGINE",
    "DEFAULT_SCRIPT_MODEL",
    "DEFAULT_INTERPRET_MODEL",
    "DEFAULT_ASSET_ENGINE",
    "load_prompt",
    "load_localized_prompt",
    "resolve_model",
    "estimate_cost_cents",
    "llm_json",
    "llm_vision_json",
    "llm_json_cached",
    "langfuse_log",
    "JsonRepairError",
];

#[pyfunction]
fn __getattr__<'p>(py: Python<'p>, name: &str) -> PyResult<Bound<'p, PyAny>> {
    let source = if REGISTRY.contains(&name) {
        "hiob_core.model_providers"
    } else if RUNTIME.contains(&name) {
        "hiob_core.llm_runtime"
    } else {
        return Err(PyAttributeError::new_err(format!(
            "module 'hiob_core' has no attribute '{name}'"
        )));
    };
    py.import(source)?.getattr(name)
}

#[pymodule]
fn hiob_core(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", "0.1.0")?;
    m.add("__all__", PyList::new(m.py(), EXPORTS)?)?;
    m.add_function(wrap_pyfunction!(__getattr__, m)?)
}
