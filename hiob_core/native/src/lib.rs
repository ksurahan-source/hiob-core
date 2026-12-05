const ENGINES: &[(&str, [f64; 3], bool)] = &[
    ("seedance_fast", [12., 16., 22.], false),
    ("seedance_hi", [16., 20., 28.], false),
    ("kling", [20., 28., 36.], false),
    ("hailuo", [18., 24., 32.], false),
    ("veo", [40., 50., 70.], false),
    ("openai_image", [4., 8., 4.], true),
    ("gemini_image", [3., 6., 3.], true),
    ("qwen-image-2.0", [2., 4., 2.], true),
    ("qwen-image-edit-max", [3., 5., 3.], true),
];
pub fn normalize_engine(raw: Option<&str>) -> String {
    let raw = raw.unwrap_or("").trim();
    let key = raw.to_lowercase().replace([' ', '-'], "_");
    if ENGINES.iter().any(|e| e.0 == raw) {
        return raw.into();
    }
    if ENGINES.iter().any(|e| e.0 == key) {
        return key;
    }
    match key.as_str() {
        "" | "openai" | "gpt_image" => "openai_image",
        "seedance" => "seedance_fast",
        "gemini" => "gemini_image",
        _ => raw,
    }
    .into()
}
pub fn normalize_resolution(raw: Option<&str>, image: bool) -> String {
    let key = raw.unwrap_or("").trim().to_lowercase().replace(' ', "");
    match key.as_str() {
        "" if image => "default",
        "" | "hd" => "720p",
        "fhd" | "fullhd" => "1080p",
        "sd" => "480p",
        "1024" | "1024x1024" => "1k",
        "2048" => "2k",
        other => other,
    }
    .into()
}
#[cfg(feature = "python")]
mod abi {
    use super::*;
    use pyo3::{
        prelude::*,
        types::{PyDict, PyFrozenSet},
    };
    #[pyfunction(name="normalize_engine",signature=(engine))]
    fn engine(engine: Option<&str>) -> String {
        super::normalize_engine(engine)
    }
    #[pyfunction(name="normalize_resolution",signature=(res,*,image=false))]
    fn resolution(res: Option<&str>, image: bool) -> String {
        super::normalize_resolution(res, image)
    }
    #[pyfunction]
    fn _env_override(py: Python<'_>, engine: &str, resolution: &str) -> Option<f64> {
        let key = format!("ENGINE_COST_{engine}_{resolution}")
            .to_uppercase()
            .replace(['.', '-'], "_");
        let raw = std::env::var(key).ok()?;
        py.import("builtins")
            .ok()?
            .getattr("float")
            .ok()?
            .call1((raw.trim(),))
            .ok()?
            .extract()
            .ok()
    }
    fn price(
        m: &Bound<'_, PyModule>,
        engine: &str,
        res: Option<&str>,
    ) -> PyResult<(String, bool, f64)> {
        let table = m.getattr("COST_TABLE")?;
        let table = table.cast::<PyDict>()?;
        let row = match table.get_item(engine)? {
            Some(v) if v.is_truthy()? => v,
            _ => table
                .get_item("openai_image")?
                .ok_or_else(|| pyo3::exceptions::PyKeyError::new_err("openai_image"))?,
        };
        let row = row.cast::<PyDict>()?;
        let image = !row.contains("720p")?;
        let res = super::normalize_resolution(res, image);
        let cost = if let Some(cost) = _env_override(m.py(), engine, &res) {
            cost
        } else {
            match row.get_item(&res)? {
                Some(v) => v.extract()?,
                None => row
                    .iter()
                    .next()
                    .ok_or_else(|| pyo3::exceptions::PyStopIteration::new_err(()))?
                    .1
                    .extract()?,
            }
        };
        Ok((res, image, cost))
    }
    #[pyfunction(pass_module,signature=(engine,resolution=None))]
    fn unit_cost_cents(
        m: &Bound<'_, PyModule>,
        engine: &str,
        resolution: Option<&str>,
    ) -> PyResult<f64> {
        Ok(price(m, &super::normalize_engine(Some(engine)), resolution)?.2)
    }
    #[pyfunction(pass_module,signature=(engine,*,resolution=None,duration_s=0.0,n_units=1))]
    fn estimate_engine_cost_cents<'py>(
        m: &Bound<'py, PyModule>,
        engine: &str,
        resolution: Option<&str>,
        duration_s: f64,
        n_units: i64,
    ) -> PyResult<Bound<'py, PyDict>> {
        let py = m.py();
        let eng = super::normalize_engine(Some(engine));
        let (res, image, unit) = price(m, &eng, resolution)?;
        let n = n_units.max(1);
        let dur = if image { 0. } else { duration_s.max(0.) };
        let total = if image {
            unit * n as f64
        } else {
            unit * dur * n as f64
        };
        let out = PyDict::new(py);
        out.set_item("engine", eng)?;
        out.set_item("resolution", res)?;
        out.set_item("unit_cents", unit)?;
        out.set_item("duration_s", dur)?;
        out.set_item("n_units", n)?;
        out.set_item(
            "total_cents",
            py.import("builtins")?.call_method1("round", (total, 4))?,
        )?;
        out.set_item("kind", if image { "image" } else { "video" })?;
        Ok(out)
    }
    #[pyfunction(pass_module)]
    fn list_engines(m: &Bound<'_, PyModule>) -> PyResult<Vec<String>> {
        let mut keys: Vec<String> = m
            .getattr("COST_TABLE")?
            .call_method0("keys")?
            .try_iter()?
            .map(|k| k?.extract())
            .collect::<PyResult<_>>()?;
        keys.sort();
        Ok(keys)
    }
    #[pymodule]
    fn engine_cost_sim(m: &Bound<'_, PyModule>) -> PyResult<()> {
        let py = m.py();
        let table = PyDict::new(py);
        for (name, values, image) in ENGINES {
            let row = PyDict::new(py);
            let keys = if *image {
                ["1k", "2k", "default"]
            } else {
                ["480p", "720p", "1080p"]
            };
            for (k, v) in keys.iter().zip(values) {
                row.set_item(k, v)?;
            }
            table.set_item(name, row)?;
        }
        m.add("COST_TABLE", table)?;
        m.add(
            "_IMAGE_ENGINES",
            PyFrozenSet::new(py, ENGINES.iter().filter(|e| e.2).map(|e| e.0))?,
        )?;
        m.add_function(wrap_pyfunction!(engine, m)?)?;
        m.add_function(wrap_pyfunction!(resolution, m)?)?;
        m.add_function(wrap_pyfunction!(_env_override, m)?)?;
        m.add_function(wrap_pyfunction!(unit_cost_cents, m)?)?;
        m.add_function(wrap_pyfunction!(estimate_engine_cost_cents, m)?)?;
        m.add_function(wrap_pyfunction!(list_engines, m)?)?;
        Ok(())
    }
}
#[test]
fn tariff_names_and_resolution_aliases() {
    assert_eq!(normalize_engine(Some("Seedance Fast")), "seedance_fast");
    assert_eq!(normalize_engine(Some("qwen-image-2.0")), "qwen-image-2.0");
    assert_eq!(normalize_resolution(Some(" Full HD "), false), "1080p");
    assert_eq!(normalize_resolution(None, true), "default");
}
#[cfg(feature = "python")]
mod llm;
#[cfg(feature = "python")]
mod platform;
#[cfg(feature = "python")]
mod providers;

#[cfg(feature = "python")]
mod prompts;

#[cfg(feature = "python")]
mod completion;

mod cache;
pub use cache::cache_key;

#[cfg(feature = "python")]
mod dispatch;

#[cfg(feature = "python")]
mod tracing;

#[cfg(feature = "python")]
mod root;

#[cfg(feature = "python")]
mod cli;

#[cfg(feature = "python")]
mod qwen;

#[cfg(feature = "python")]
mod claude;

#[cfg(feature = "python")]
mod runtime;
