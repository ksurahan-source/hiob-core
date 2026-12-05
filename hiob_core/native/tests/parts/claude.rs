use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
};

#[test]
fn anthropic_text_and_vision_keep_repair_usage_and_request_scope() -> PyResult<()> {
    Python::attach(|py| {
        let rt = py.import("hiob_core.llm_runtime")?;
        let mock = py.import("unittest.mock")?;
        let patch = mock.getattr("patch")?;
        let ns = py.import("types")?.getattr("SimpleNamespace")?;
        for vision in [false, true] {
            for mode in ["valid", "repair", "failure", "array", "missing"] {
                let module = mock.call_method0("Mock")?;
                let constructor = module.getattr("Anthropic")?;
                let client = constructor.getattr("return_value")?;
                client
                    .getattr("with_options")?
                    .setattr("return_value", &client)?;
                let create = client.getattr("messages")?.getattr("create")?;
                let replies = PyList::empty(py);
                let raws = match mode {
                    "valid" => vec![r#"{"ok":1}"#],
                    "repair" => vec!["broken", r#"{"ok":1}"#],
                    "failure" => vec!["broken", "invalid"],
                    "array" => vec!["[]"],
                    _ => vec![],
                };
                for (index, raw) in raws.into_iter().enumerate() {
                    let noise = ns.call0()?;
                    noise.setattr("type", "tool")?;
                    noise.setattr("text", "ignored")?;
                    let text = ns.call0()?;
                    text.setattr("type", "text")?;
                    text.setattr("text", raw)?;
                    let response = ns.call0()?;
                    response.setattr("content", PyList::new(py, [noise, text])?)?;
                    if mode == "valid" {
                        response.setattr("usage", py.None())?;
                    } else {
                        let usage = ns.call0()?;
                        usage.setattr("input_tokens", 2 + index * 2)?;
                        usage.setattr("output_tokens", 3 + index * 2)?;
                        response.setattr("usage", usage)?;
                    }
                    replies.append(response)?;
                }
                create.setattr("side_effect", replies)?;
                let mods = PyDict::new(py);
                if mode == "missing" {
                    mods.set_item("anthropic", py.None())?;
                } else {
                    mods.set_item("anthropic", module)?;
                }
                let env = PyDict::new(py);
                for (k, v) in [
                    ("ANTHROPIC_API_KEY", "fixture"),
                    ("HIOB_LLM_CLI", "0"),
                    ("ANTHROPIC_MAX_TOKENS", "123"),
                    ("ANTHROPIC_TIMEOUT_S", "300"),
                    ("ANTHROPIC_MAX_RETRIES", "1"),
                ] {
                    env.set_item(k, v)?;
                }
                let key =
                    patch.call_method1("dict", (py.import("os")?.getattr("environ")?, env))?;
                let package =
                    patch.call_method1("dict", (py.import("sys")?.getattr("modules")?, mods))?;
                let args = PyDict::new(py);
                for (k, v) in [("system", "s"), ("user", "u"), ("model", "claude-opus")] {
                    args.set_item(k, v)?;
                }
                let route = if vision {
                    args.set_item("image_urls", vec!["one", "two"])?;
                    "_anthropic_vision_json"
                } else {
                    if mode == "valid" {
                        args.set_item("temperature", 0.3)?;
                    }
                    "_anthropic_json"
                };
                key.call_method0("start")?;
                package.call_method0("start")?;
                let result = rt.call_method(route, (), Some(&args));
                package.call_method0("stop")?;
                key.call_method0("stop")?;
                if mode == "missing" {
                    assert!(result
                        .unwrap_err()
                        .to_string()
                        .contains("anthropic package is required"));
                    continue;
                }
                let kwargs = if vision {
                    client.getattr("with_options")?
                } else {
                    constructor
                }
                .getattr("call_args")?
                .getattr("kwargs")?;
                assert_eq!(kwargs.get_item("timeout")?.extract::<f64>()?, 300.);
                assert_eq!(kwargs.get_item("max_retries")?.extract::<i64>()?, 1);
                let first = create
                    .getattr("call_args_list")?
                    .get_item(0)?
                    .getattr("kwargs")?;
                assert_eq!(first.get_item("max_tokens")?.extract::<i64>()?, 123);
                if vision {
                    assert_eq!(
                        first
                            .get_item("messages")?
                            .get_item(0)?
                            .get_item("content")?
                            .len()?,
                        3
                    );
                } else {
                    assert_eq!(first.contains("temperature")?, mode == "valid");
                }
                if mode == "failure" {
                    let err = result.unwrap_err();
                    assert!(err.is_instance(py, &rt.getattr("JsonRepairError")?));
                    assert_eq!(err.value(py).getattr("tokens_in")?.extract::<i64>()?, 6);
                    assert_eq!(err.value(py).getattr("tokens_out")?.extract::<i64>()?, 8);
                } else if mode == "array" {
                    assert!(result
                        .unwrap_err()
                        .to_string()
                        .contains("not a JSON object"));
                } else {
                    let (body, i, o): (Bound<'_, PyDict>, i64, i64) = result?.extract()?;
                    assert_eq!(body.get_item("ok")?.unwrap().extract::<i64>()?, 1);
                    assert_eq!((i, o), if mode == "valid" { (0, 0) } else { (6, 8) });
                }
            }
        }
        Ok(())
    })
}
