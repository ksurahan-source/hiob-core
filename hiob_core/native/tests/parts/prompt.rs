use super::*;

#[test]
fn prompt_resolution_and_localized_cache() -> PyResult<()> {
    Python::attach(|py| {
        let runtime = py.import("hiob_core.llm_runtime")?;
        let temp = py.import("tempfile")?.call_method0("TemporaryDirectory")?;
        let path = py.import("pathlib")?.getattr("Path")?;
        let dir = path.call1((temp.getattr("name")?,))?;
        let file = |name| dir.call_method1("joinpath", (name,));
        let env = py.import("os")?.getattr("environ")?;
        let patch = py.import("unittest.mock")?.getattr("patch")?;
        let settings = PyDict::new(py);
        settings.set_item("HIOB_PROMPT_DIR", &dir.str()?)?;
        let env_scope = patch.call_method1("dict", (&env, settings))?;
        let dir_scope = patch.call_method1("object", (&runtime, "_PROMPT_DIR", &dir))?;
        env_scope.call_method0("start")?;
        dir_scope.call_method0("start")?;
        let res = (|| -> PyResult<()> {
            assert!(runtime
                .call_method1("_is_usable_dir", (&dir,))?
                .is_truthy()?);
            assert!(!runtime
                .call_method1("_is_usable_dir", (file("missing")?,))?
                .is_truthy()?);
            assert!(runtime.call_method0("_resolve_prompt_dir")?.eq(&dir)?);
            runtime.getattr("_PROMPT_CACHE")?.call_method0("clear")?;
            file("base.txt")?.call_method1("write_text", ("  base prompt  ",))?;
            file("base_ko.txt")?.call_method1("write_text", ("한국어",))?;
            let load = |name| {
                runtime
                    .call_method1("load_prompt", (name,))?
                    .extract::<String>()
            };
            assert_eq!(load("base")?, "base prompt");
            file("base.txt")?.call_method1("write_text", ("changed",))?;
            assert_eq!(load("base")?, "base prompt");
            for (locale, value) in [
                (Some(" KO "), "한국어"),
                (Some("fr"), "base prompt"),
                (None, "base prompt"),
            ] {
                assert_eq!(
                    runtime
                        .call_method1("load_localized_prompt", ("base", locale))?
                        .extract::<String>()?,
                    value
                );
            }
            let permission = py.import("builtins")?.getattr("PermissionError")?;
            for (method, target) in [("is_dir", "directory"), ("read_text", "file")] {
                let args = PyDict::new(py);
                args.set_item("side_effect", &permission)?;
                let mock = py
                    .import("unittest.mock")?
                    .call_method("Mock", (), Some(&args))?;
                let scope = patch.call_method1("object", (&path, method, mock))?;
                scope.call_method0("start")?;
                let result = (|| -> PyResult<()> {
                    if target == "directory" {
                        assert!(!runtime
                            .call_method1("_is_usable_dir", (&dir,))?
                            .is_truthy()?);
                        assert!(runtime
                            .call_method0("_resolve_prompt_dir")?
                            .is_instance(&path)?);
                    } else {
                        assert_eq!(load("unreadable")?, "");
                    }
                    Ok(())
                })();
                scope.call_method0("stop")?;
                result?;
            }
            Ok(())
        })();
        dir_scope.call_method0("stop")?;
        env_scope.call_method0("stop")?;
        temp.call_method0("cleanup")?;
        res
    })
}
