use pyo3::{
    prelude::*,
    types::{PyDict, PyModule},
};
use std::collections::BTreeSet;

#[test]
fn lazy_exports_and_platform_reexports() -> PyResult<()> {
    Python::attach(|py| {
        let root = py.import("hiob_core")?;
        let runtime = py.import("hiob_core.llm_runtime")?;
        assert!(root
            .call_method1("__getattr__", ("llm_json",))?
            .is(&runtime.getattr("llm_json")?));
        assert!(root
            .call_method1("__getattr__", ("missing",))
            .unwrap_err()
            .to_string()
            .contains("missing"));
        for name in [
            "client",
            "notify",
            "brand_kit",
            "role_artifacts",
            "storage",
            "pronunciation",
        ] {
            let core = py.import(format!("hiob_core.platform.{name}"))?;
            let original = py.import(format!("hiob_platform.{name}"))?;
            for attr in original.dir()?.iter() {
                let key: String = attr.extract()?;
                if !key.starts_with("__") {
                    assert!(
                        core.getattr(&key)?.is(&original.getattr(&key)?),
                        "{name}.{key}"
                    );
                }
            }
        }
        Ok(())
    })
}

#[test]
fn cost_items_and_duration_units() -> PyResult<()> {
    Python::attach(|py| {
        let runtime = py.import("hiob_core.llm_runtime")?;
        let item = runtime
            .call_method1("cost_line_item", ("gpt-4o-mini", 1000, 500))?
            .cast_into::<PyDict>()?;
        let keys: BTreeSet<String> = item.keys().extract::<Vec<String>>()?.into_iter().collect();
        assert_eq!(
            keys,
            ["model", "tokens_in", "tokens_out", "est_cost"]
                .map(str::to_owned)
                .into_iter()
                .collect()
        );
        assert_eq!(
            item.get_item("model")?.unwrap().extract::<String>()?,
            "gpt-4o-mini"
        );
        assert_eq!(item.get_item("tokens_in")?.unwrap().extract::<i64>()?, 1000);
        assert_eq!(item.get_item("tokens_out")?.unwrap().extract::<i64>()?, 500);
        let expected: f64 = runtime
            .call_method1("estimate_cost_cents", ("gpt-4o-mini", 1000, 500))?
            .extract()?;
        assert!(expected >= 0.);
        assert_eq!(
            item.get_item("est_cost")?.unwrap().extract::<f64>()?,
            expected
        );
        let engine = py.import("hiob_core.engine_cost_sim")?;
        let table = engine.getattr("COST_TABLE")?;
        assert!(table.contains("seedance_fast")? && table.contains("openai_image")?);
        assert!(engine.call_method0("list_engines")?.len()? >= 5);
        for (value, canonical) in [
            ("seedance_fast", "seedance_fast"),
            ("Seedance Fast", "seedance_fast"),
            ("seedance", "seedance_fast"),
            ("custom", "custom"),
        ] {
            assert_eq!(
                engine
                    .call_method1("normalize_engine", (value,))?
                    .extract::<String>()?,
                canonical
            );
        }
        assert_eq!(
            engine
                .call_method1("normalize_engine", (py.None(),))?
                .extract::<String>()?,
            "openai_image"
        );
        let opts = PyDict::new(py);
        opts.set_item("image", true)?;
        assert_eq!(
            engine
                .call_method("normalize_resolution", (py.None(),), Some(&opts))?
                .extract::<String>()?,
            "default"
        );
        for (value, canonical) in [
            (None, "720p"),
            (Some(" Full HD "), "1080p"),
            (Some("custom"), "custom"),
        ] {
            assert_eq!(
                engine
                    .call_method1("normalize_resolution", (value,))?
                    .extract::<String>()?,
                canonical
            );
        }
        let cost = |name, res, dur, units| {
            let args = PyDict::new(py);
            args.set_item("resolution", res)?;
            args.set_item("duration_s", dur)?;
            args.set_item("n_units", units)?;
            engine.call_method("estimate_engine_cost_cents", (name,), Some(&args))
        };
        let five = cost("seedance_fast", "720p", 5, 1)?;
        let ten = cost("seedance_fast", "720p", 10, 1)?;
        assert_eq!(five.get_item("kind")?.extract::<String>()?, "video");
        assert_eq!(
            ten.get_item("total_cents")?.extract::<f64>()?,
            five.get_item("total_cents")?.extract::<f64>()? * 2.
        );
        let unit = |name, res| -> PyResult<f64> {
            engine
                .call_method1("unit_cost_cents", (name, res))?
                .extract()
        };
        assert_eq!(
            five.get_item("unit_cents")?.extract::<f64>()?,
            unit("seedance_fast", "720p")?
        );
        let image = cost("openai_image", "1k", 99, 2)?;
        assert_eq!(image.get_item("kind")?.extract::<String>()?, "image");
        assert_eq!(
            image.get_item("total_cents")?.extract::<f64>()?,
            unit("openai_image", "1k")? * 2.
        );
        let clipped = cost("seedance_fast", "sd", -1, 0)?;
        assert_eq!(clipped.get_item("duration_s")?.extract::<f64>()?, 0.);
        assert_eq!(clipped.get_item("n_units")?.extract::<i64>()?, 1);
        let env = py.import("os")?.getattr("environ")?;
        let patch = py
            .import("unittest.mock")?
            .getattr("patch")?
            .getattr("dict")?;
        for (setting, want) in [("99.5", 99.5), ("invalid", 16.)] {
            let values = PyDict::new(py);
            values.set_item("ENGINE_COST_SEEDANCE_FAST_720P", setting)?;
            let scope = patch.call1((&env, values))?;
            scope.call_method0("start")?;
            let actual = unit("seedance_fast", "720p");
            scope.call_method0("stop")?;
            assert_eq!(actual?, want);
        }
        assert_eq!(unit("openai_image", "unknown")?, 4.);
        assert_eq!(unit("unknown", "unknown")?, 4.);
        Ok(())
    })
}

#[test]
fn distribution_metadata_and_lock() -> PyResult<()> {
    Python::attach(|py| {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let pyproject = std::fs::read_to_string(root.join("pyproject.toml"))?;
        let parsed = PyModule::import(py, "tomllib")?.call_method1("loads", (pyproject,))?;
        assert_eq!(
            parsed
                .get_item("project")?
                .get_item("requires-python")?
                .extract::<String>()?,
            ">=3.11"
        );
        assert!(root.join("uv.lock").is_file());
        Ok(())
    })
}
mod registry {
    use super::*;
    include!("parts/registry.rs");
}
mod prompt {
    include!("parts/prompt.rs");
}
mod platform {
    include!("parts/platform.rs");
}
mod completion {
    include!("parts/completion.rs");
}
mod stream {
    include!("parts/stream.rs");
}
mod claude {
    include!("parts/claude.rs");
}
mod extras {
    include!("parts/extras.rs");
}
