#[test]
fn registry_resolution_and_model_capabilities() -> PyResult<()> {
    Python::attach(|py| {
        let m = py.import("hiob_core.model_providers")?;
        for (fn_name, key, val, want) in [
            ("resolve_script_model", "", "", "qwen"),
            ("resolve_script_model", "script_model", "gpt", "gpt"),
            ("resolve_script_model", "script_llm", "gpt", "gpt"),
            ("resolve_script_model", "script_model", "claude", "claude"),
            ("script_model_id", "", "", "qwen3.7-max"),
            ("script_model_id", "script_model", "gpt", "gpt-4o"),
            (
                "script_model_id",
                "script_model",
                "claude",
                "claude-opus-4-8",
            ),
            ("resolve_interpret_model", "", "", "qwen"),
            (
                "resolve_interpret_model",
                "interpret_model",
                "gpt_mini",
                "gpt_mini",
            ),
            ("resolve_interpret_model", "script_model", "gpt", "qwen"),
            ("interpret_model_id", "", "", "qwen3.7-plus"),
            (
                "interpret_model_id",
                "interpret_model",
                "gpt_mini",
                "gpt-4o-mini",
            ),
            ("resolve_asset_engine", "", "", "openai_image"),
            ("resolve_asset_engine", "asset_engine", "kling", "kling"),
        ] {
            let brief = PyDict::new(py);
            if !key.is_empty() {
                brief.set_item(key, val)?;
            } else {
                assert_eq!(
                    m.call_method1(fn_name, (py.None(),))?.extract::<String>()?,
                    want
                );
            }
            assert_eq!(
                m.call_method1(fn_name, (brief,))?.extract::<String>()?,
                want
            );
        }
        for (f, v, want) in [
            ("normalize_script_model", "claude-opus-4-8", "claude"),
            ("normalize_script_model", "opus", "claude"),
            ("normalize_script_model", "gpt-4o", "gpt"),
            ("normalize_script_model", "gpt4o", "gpt"),
            ("normalize_script_model", "qwen3.7-max", "qwen"),
            ("normalize_asset_engine", "seedance", "seedance_fast"),
            ("normalize_asset_engine", "seedance_hi", "seedance_hi"),
            ("normalize_asset_engine", "openai", "openai_image"),
            ("normalize_asset_engine", "gpt-image", "openai_image"),
        ] {
            assert_eq!(m.call_method1(f, (v,))?.extract::<String>()?, want);
        }
        for (style, want) in [
            ("branded", "openai_image"),
            ("ugc", "seedance_fast"),
            ("cine", "seedance_hi"),
        ] {
            let options = PyDict::new(py);
            options.set_item("style_mode", style)?;
            assert_eq!(
                m.call_method("resolve_asset_engine", (PyDict::new(py),), Some(&options))?
                    .extract::<String>()?,
                want
            );
            let explicit = PyDict::new(py);
            explicit.set_item("asset_engine", "kling")?;
            assert_eq!(
                m.call_method("resolve_asset_engine", (explicit,), Some(&options))?
                    .extract::<String>()?,
                "kling"
            );
        }
        for (engine, video) in [
            ("seedance_fast", true),
            ("kling", true),
            ("openai_image", false),
            ("gemini_image", false),
        ] {
            assert_eq!(
                m.call_method1("engine_produces_video", (engine,))?
                    .extract::<bool>()?,
                video
            );
        }
        assert!(m
            .call_method1("engine_is_live", ("openai_image",))?
            .extract::<bool>()
            .is_ok());
        assert!(!m
            .call_method1("engine_is_live", ("unknown_engine",))?
            .extract::<bool>()?);
        for (registry, fields) in [
            ("ASSET_ENGINES", &["id", "kind", "status"][..]),
            ("SCRIPT_MODELS", &["id", "model", "env", "status"][..]),
            ("INTERPRET_MODELS", &["id", "model", "env", "status"][..]),
        ] {
            for (id, spec) in m.getattr(registry)?.cast_into::<PyDict>()? {
                for &field in fields {
                    assert!(spec.contains(field)?);
                }
                assert!(spec.get_item("id")?.eq(id)?);
            }
        }
        Ok(())
    })
}

#[test]
fn credentials_and_model_overrides_are_scoped() -> PyResult<()> {
    Python::attach(|py| {
        let m = py.import("hiob_core.model_providers")?;
        for (model, key) in [
            ("qwen3.7-max", "DASHSCOPE_API_KEY"),
            ("claude-opus-4-8", "ANTHROPIC_API_KEY"),
            ("gpt-4o", "OPENAI_API_KEY"),
            ("gemini-2.0-flash", "GEMINI_API_KEY"),
        ] {
            let names: Vec<String> = m
                .call_method1("env_names_for_llm_model", (model,))?
                .extract()?;
            assert!(names.iter().any(|k| k == key));
        }
        let env = py.import("os")?.getattr("environ")?;
        let values = PyDict::new(py);
        for key in ["GEMINI_API_KEY", "GOOGLE_API_KEY", "DASHSCOPE_API_KEY"] {
            values.set_item(key, "")?;
        }
        values.set_item("CLAUDE_SCRIPT_MODEL", "claude-sonnet-4-6")?;
        let scope = py
            .import("unittest.mock")?
            .getattr("patch")?
            .getattr("dict")?
            .call1((&env, &values))?;
        scope.call_method0("start")?;
        let res = (|| -> PyResult<()> {
            let brief = PyDict::new(py);
            brief.set_item("script_model", "claude")?;
            assert_eq!(
                m.call_method1("script_model_id", (brief,))?
                    .extract::<String>()?,
                "claude-sonnet-4-6"
            );
            assert_eq!(
                m.call_method1("resolve_script_model", (py.None(),))?
                    .extract::<String>()?,
                "qwen"
            );
            let options = PyDict::new(py);
            options.set_item("purpose", "script_candidates")?;
            let require = || m.call_method("require_llm_api_key", ("qwen3.7-max",), Some(&options));
            let message = require().unwrap_err().to_string();
            for expected in [
                "LLM_API_KEY_MISSING",
                "DASHSCOPE_API_KEY",
                "script_candidates",
            ] {
                assert!(message.contains(expected));
            }
            assert!(m
                .call_method1("require_script_llm_credentials", (PyDict::new(py),))
                .unwrap_err()
                .to_string()
                .contains("DASHSCOPE_API_KEY"));
            env.set_item("DASHSCOPE_API_KEY", "offline-fixture")?;
            assert_eq!(require()?.extract::<String>()?, "offline-fixture");
            assert_eq!(
                m.call_method1("require_script_llm_credentials", (PyDict::new(py),))?
                    .extract::<String>()?,
                "qwen3.7-max"
            );
            assert!(!m
                .call_method1("llm_api_key_present", ("gemini-test",))?
                .extract::<bool>()?);
            env.set_item("GOOGLE_API_KEY", "offline-fixture")?;
            assert!(m
                .call_method1("llm_api_key_present", ("gemini-test",))?
                .extract::<bool>()?);
            Ok(())
        })();
        scope.call_method0("stop")?;
        res
    })
}
