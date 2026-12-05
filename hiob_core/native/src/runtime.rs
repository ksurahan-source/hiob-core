use pyo3::{prelude::*, types::PyDict};
use std::path::{Path, PathBuf};

#[pyfunction(signature=(instance,message,*,tokens_in=None,tokens_out=None))]
fn init_repair_error(
    instance: &Bound<'_, PyAny>,
    message: &Bound<'_, PyAny>,
    tokens_in: Option<&Bound<'_, PyAny>>,
    tokens_out: Option<&Bound<'_, PyAny>>,
) -> PyResult<()> {
    let py = instance.py();
    let builtins = py.import("builtins")?;
    builtins
        .getattr("ValueError")?
        .call_method1("__init__", (instance, message))?;
    for (name, n) in [("tokens_in", tokens_in), ("tokens_out", tokens_out)] {
        if let Some(v) = n {
            if v.is_truthy()? {
                instance.setattr(name, builtins.call_method1("int", (v,))?)?;
                continue;
            }
        }
        instance.setattr(name, 0)?;
    }
    Ok(())
}

fn default_prompt_dir(anchor: &Path) -> PathBuf {
    let root = Path::new("/root/prompts");
    std::env::var_os("HIOB_PROMPT_DIR")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .into_iter()
        .chain(std::iter::once(root.to_owned()))
        .chain(
            anchor
                .ancestors()
                .skip(1)
                .map(|p| p.join("apps/modal/prompts")),
        )
        .find(|p| p.is_dir())
        .unwrap_or_else(|| root.to_owned())
}

#[pymodule]
fn llm_runtime(m: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = m.py();
    let support = py.import("hiob_core._llm_support")?;
    for (k, v) in support.dict() {
        let name: String = k.extract()?;
        if !name.starts_with("__") {
            m.add(name, v)?;
        }
    }
    for name in ["json", "os", "time"] {
        m.add(name, py.import(name)?)?;
    }
    m.add("OpenAI", py.import("openai")?.getattr("OpenAI")?)?;
    m.add("_QWEN_PLUS_MODEL", "qwen3.7-plus")?;
    m.add(
        "_QWEN_OPENAI_BASE",
        "https://ws-15myo7yelloeewav.ap-northeast-1.maas.aliyuncs.com/compatible-mode/v1",
    )?;
    m.add(
        "_GEMINI_OPENAI_BASE",
        "https://generativelanguage.googleapis.com/v1beta/openai/",
    )?;
    let anchor: PathBuf = py.import("hiob_core")?.getattr("__file__")?.extract()?;
    m.add(
        "_PROMPT_DIR",
        py.import("pathlib")?
            .call_method1("Path", (default_prompt_dir(&anchor),))?,
    )?;
    m.add("_PROMPT_CACHE", PyDict::new(py))?;
    let tiers = PyDict::new(py);
    tiers.set_item("cheap", ("HIOB_CHEAP_MODEL", "qwen3.6-flash"))?;
    tiers.set_item("default", ("HIOB_DEFAULT_MODEL", "qwen3.7-plus"))?;
    tiers.set_item("premium", ("HIOB_PREMIUM_MODEL", "qwen3.7-max"))?;
    m.add("TIER_ENV", tiers)?;
    m.add("_LANGFUSE_CLIENT", py.None())?;
    m.add("_LANGFUSE_INIT_TRIED", false)?;
    m.add("_CACHE_TTL_DEFAULT", 3600)?;
    let namespace = PyDict::new(py);
    namespace.set_item("__module__", "hiob_core.llm_runtime")?;
    let init = wrap_pyfunction!(init_repair_error, m)?;
    namespace.set_item(
        "__init__",
        py.import("functools")?
            .call_method1("partialmethod", (init,))?,
    )?;
    let builtins = py.import("builtins")?;
    let class = builtins.call_method1(
        "type",
        (
            "JsonRepairError",
            (builtins.getattr("ValueError")?,),
            namespace,
        ),
    )?;
    m.add("JsonRepairError", class)
}
