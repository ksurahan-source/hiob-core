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
