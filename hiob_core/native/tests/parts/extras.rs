use pyo3::{prelude::*, types::PyDict};

#[test]
fn tracing_initialization_cache_and_transport_errors() -> PyResult<()> {
    Python::attach(|py| {
        let rt = py.import("hiob_core.llm_runtime")?;
        let mock = py.import("unittest.mock")?;
        let patch = mock.getattr("patch")?;
        for mode in ["missing", "init_failure", "trace_failure", "ready"] {
            let module = mock.call_method0("Mock")?;
            let constructor = module.getattr("Langfuse")?;
            let client = constructor.getattr("return_value")?;
            let trace = client.getattr("trace")?.getattr("return_value")?;
            trace.setattr("id", "new")?;
            let error = py.import("builtins")?.getattr("RuntimeError")?;
            if mode == "init_failure" {
                constructor.setattr("side_effect", &error)?;
            }
            if mode == "trace_failure" {
                client.getattr("trace")?.setattr("side_effect", &error)?;
            }
            let modules = PyDict::new(py);
            modules.set_item("langfuse", module)?;
            let env = PyDict::new(py);
            for key in ["LANGFUSE_SECRET_KEY", "LANGFUSE_PUBLIC_KEY"] {
                env.set_item(key, if mode == "missing" { "" } else { "fixture" })?;
            }
            let package =
                patch.call_method1("dict", (py.import("sys")?.getattr("modules")?, modules))?;
            let keys = patch.call_method1("dict", (py.import("os")?.getattr("environ")?, env))?;
            let tried = patch.call_method1("object", (&rt, "_LANGFUSE_INIT_TRIED", false))?;
            let cached = patch.call_method1("object", (&rt, "_LANGFUSE_CLIENT", py.None()))?;
            for p in [&package, &keys, &tried, &cached] {
                p.call_method0("start")?;
            }
            let args = PyDict::new(py);
            for (k, v) in [("role", "writer"), ("model", "m"), ("trace_id", "old")] {
                args.set_item(k, v)?;
            }
            args.set_item("prompt", "한".repeat(5000))?;
            args.set_item("response", "글".repeat(5000))?;
            args.set_item("tokens_in", 1)?;
            args.set_item("tokens_out", 2)?;
            let result = rt.call_method("langfuse_log", (), Some(&args));
            let second = rt.call_method0("_langfuse");
            for p in [&cached, &tried, &keys, &package] {
                p.call_method0("stop")?;
            }
            assert_eq!(
                result?.extract::<String>()?,
                if mode == "ready" { "new" } else { "old" }
            );
            assert_eq!(
                second?.is_none(),
                matches!(mode, "missing" | "init_failure")
            );
            assert_eq!(
                constructor.getattr("call_count")?.extract::<usize>()?,
                usize::from(mode != "missing")
            );
            if mode == "ready" {
                let kwargs = trace
                    .getattr("generation")?
                    .getattr("call_args")?
                    .getattr("kwargs")?;
                for k in ["input", "output"] {
                    assert_eq!(kwargs.get_item(k)?.len()?, 4000);
                }
            }
        }
        Ok(())
    })
}

#[test]
fn completion_json_and_model_metadata() -> PyResult<()> {
    Python::attach(|py| {
        let rt = py.import("hiob_core.llm_runtime")?;
        for (raw, expected) in [
            ("{\"a\":1}", "1"),
            ("pre {\"a\":2} post", "2"),
            ("pre {\"a\":\"x\u{1}y\"} post", "x\u{1}y"),
        ] {
            assert_eq!(
                rt.call_method1("_parse_json_text", (raw,))?
                    .get_item("a")?
                    .str()?
                    .to_str()?,
                expected
            );
        }
        for raw in ["not json", "prefix {broken} suffix"] {
            assert!(rt
                .call_method1("_parse_json_text", (raw,))
                .unwrap_err()
                .is_instance(py, &py.import("json")?.getattr("JSONDecodeError")?));
        }
        let args = PyDict::new(py);
        args.set_item("tokens_in", py.None())?;
        args.set_item("tokens_out", 2)?;
        let error = rt.call_method("JsonRepairError", ("bad",), Some(&args))?;
        assert_eq!(error.getattr("tokens_in")?.extract::<i64>()?, 0);
        assert_eq!(error.getattr("tokens_out")?.extract::<i64>()?, 2);
        assert!(rt
            .call_method1("_is_claude_model", ("Claude-Opus",))?
            .is_truthy()?);
        assert!(!rt
            .call_method1("_is_claude_model", (py.None(),))?
            .is_truthy()?);
        assert_eq!(
            rt.call_method1("_usage_tokens", (py.None(),))?
                .extract::<(i64, i64)>()?,
            (0, 0)
        );
        Ok(())
    })
}
