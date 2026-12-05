use pyo3::prelude::*;

// Import the authoritative module by qualified name. The source package also
// exports a function named notify, which must not replace its notify module.
fn reexport(m: &Bound<'_, PyModule>, name: &str) -> PyResult<()> {
    let source = m
        .py()
        .import("importlib")?
        .call_method1("import_module", (format!("hiob_platform.{name}"),))?;
    for key in source.dir()?.iter() {
        let key: String = key.extract()?;
        if !key.starts_with("__") {
            m.add(&key, source.getattr(&key)?)?;
        }
    }
    m.add("_src", source)
}

macro_rules! platform_module {
    ($name:ident) => {
        #[pymodule]
        fn $name(m: &Bound<'_, PyModule>) -> PyResult<()> {
            reexport(m, stringify!($name))
        }
    };
}
platform_module!(brand_kit);
platform_module!(client);
platform_module!(notify);
platform_module!(pronunciation);
platform_module!(role_artifacts);
platform_module!(storage);

include!("platform_exports.rs");

#[pyfunction(signature=(client,span_id,*,status="ok",output_preview=None,error=None,attributes_patch=None))]
fn end_span<'py>(
    client: &Bound<'py, PyAny>,
    span_id: &str,
    status: &str,
    output_preview: Option<&Bound<'py, PyAny>>,
    error: Option<&Bound<'py, PyAny>>,
    attributes_patch: Option<&Bound<'py, pyo3::types::PyDict>>,
) -> PyResult<Bound<'py, PyAny>> {
    use pyo3::types::PyDict;
    let py = client.py();
    let payload = PyDict::new(py);
    payload.set_item("status", status)?;
    payload.set_item("ended_at", "now()")?;
    if let Some(value) = output_preview {
        payload.set_item("output_preview", value)?;
    }
    if let Some(value) = error {
        payload.set_item("error", value)?;
    }
    if let Some(patch) = attributes_patch {
        let rows = client
            .call_method1("table", ("span",))?
            .call_method1("select", ("attributes",))?
            .call_method1("eq", ("id", span_id))?
            .call_method1("limit", (1,))?
            .call_method0("execute")?
            .getattr("data")?;
        let attrs = PyDict::new(py);
        if rows.is_truthy()? {
            let prev = rows.get_item(0)?.call_method1("get", ("attributes",))?;
            if prev.is_truthy()? {
                attrs.call_method1("update", (prev,))?;
            }
        }
        attrs.update(patch.as_mapping())?;
        payload.set_item("attributes", attrs)?;
    }
    let rows = client
        .call_method1("table", ("span",))?
        .call_method1("update", (payload,))?
        .call_method1("eq", ("id", span_id))?
        .call_method0("execute")?
        .getattr("data")?;
    if rows.is_truthy()? {
        rows.get_item(0)
    } else {
        Ok(PyDict::new(py).into_any())
    }
}
#[pymodule(name = "platform")]
fn platform_package(root: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = root.py();
    let registry = py.import("sys")?.getattr("modules")?;
    let runs = PyModule::new(py, "hiob_core.platform.runs")?;
    reexport(&runs, "runs")?;
    runs.add_function(wrap_pyfunction!(end_span, &runs)?)?;
    registry.set_item("hiob_core.platform.runs", &runs)?;
    root.add("runs", &runs)?;
    let placement = py.import("hiob_platform.placement")?;
    registry.set_item("hiob_core.platform.placement", &placement)?;
    root.add("placement", placement)?;
    for &(path, fields) in PLATFORM_IMPORTS {
        let module = if path == "hiob_platform.runs" {
            runs.clone()
        } else {
            py.import(path)?
        };
        for &key in fields {
            root.add(key, module.getattr(key)?)?;
        }
    }
    root.add("__all__", pyo3::types::PyList::new(py, PLATFORM_EXPORTS)?)?;
    root.add("__version__", "0.1.0")
}
