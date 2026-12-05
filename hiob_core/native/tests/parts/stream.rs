use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
};

#[test]
fn streamed_json_usage_callbacks_and_object_guard() -> PyResult<()> {
    Python::attach(|py| {
        let runtime = py.import("hiob_core.llm_runtime")?;
        let mock = py.import("unittest.mock")?;
        let patch = mock.getattr("patch")?;
        for mode in ["partial", "callback_error", "empty", "array"] {
            let chunks = PyList::empty(py);
            let texts = match mode {
                "partial" => vec![Some("{\"a\":"), None, Some("1}")],
                "callback_error" => vec![Some("{}")],
                "array" => vec![Some("[]")],
                _ => vec![],
            };
            let make = py.import("types")?.getattr("SimpleNamespace")?;
            for (index, text) in texts.into_iter().enumerate() {
                let chunk = make.call0()?;
                let choices = PyList::empty(py);
                if let Some(text) = text {
                    let choice = make.call0()?;
                    let delta = make.call0()?;
                    delta.setattr("content", text)?;
                    choice.setattr("delta", delta)?;
                    choices.append(choice)?;
                }
                chunk.setattr("choices", choices)?;
                if index == 2 {
                    let usage = make.call0()?;
                    usage.setattr("prompt_tokens", 9)?;
                    usage.setattr("completion_tokens", 10)?;
                    chunk.setattr("usage", usage)?;
                } else {
                    chunk.setattr("usage", py.None())?;
                }
                chunks.append(chunk)?;
            }
            let client = mock.call_method0("Mock")?;
            let create = client
                .getattr("chat")?
                .getattr("completions")?
                .getattr("create")?;
            create.setattr("return_value", chunks)?;
            let cb = mock.call_method0("Mock")?;
            if mode == "callback_error" {
                cb.setattr(
                    "side_effect",
                    py.import("builtins")?.getattr("RuntimeError")?,
                )?;
            }
            let args = PyDict::new(py);
            for (k, v) in [("model", "gpt"), ("system", "s"), ("user", "u")] {
                args.set_item(k, v)?;
            }
            args.set_item("on_partial", &cb)?;
            args.set_item("temperature", py.None())?;
            let time = mock.call_method0("Mock")?;
            time.setattr("side_effect", vec![1., 1.1])?;
            let clock = patch.call_method1("object", (py.import("time")?, "monotonic", time))?;
            clock.call_method0("start")?;
            let result = runtime.call_method("_openai_stream_json", (client,), Some(&args));
            clock.call_method0("stop")?;
            let request = create.getattr("call_args")?.getattr("kwargs")?;
            assert!(request.get_item("stream")?.is_truthy()?);
            assert!(request
                .get_item("stream_options")?
                .get_item("include_usage")?
                .is_truthy()?);
            if mode == "array" {
                assert!(result
                    .unwrap_err()
                    .to_string()
                    .contains("not a JSON object"));
                continue;
            }
            let (body, i, o): (Bound<'_, PyDict>, i64, i64) = result?.extract()?;
            if mode == "partial" {
                assert_eq!((i, o), (9, 10));
                assert_eq!(body.get_item("a")?.unwrap().extract::<i64>()?, 1);
                cb.call_method1("assert_called_once_with", ("{\"a\":",))?;
            } else {
                assert_eq!((body.len(), i, o), (0, 0, 0));
            }
        }
        Ok(())
    })
}
