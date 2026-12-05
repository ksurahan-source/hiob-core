use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
};

fn response<'p>(py: Python<'p>, raw: &str, input: i64, output: i64) -> PyResult<Bound<'p, PyAny>> {
    let namespace = py.import("types")?.getattr("SimpleNamespace")?;
    let message = namespace.call0()?;
    message.setattr("content", raw)?;
    let choice = namespace.call0()?;
    choice.setattr("message", message)?;
    let usage = namespace.call0()?;
    usage.setattr("prompt_tokens", input)?;
    usage.setattr("completion_tokens", output)?;
    let result = namespace.call0()?;
    result.setattr("choices", PyList::new(py, [choice])?)?;
    result.setattr("usage", usage)?;
    Ok(result)
}

#[test]
fn nonstream_completions_and_repair_accounting() -> PyResult<()> {
    Python::attach(|py| {
        let runtime = py.import("hiob_core.llm_runtime")?;
        let mock = py.import("unittest.mock")?;
        for (route, model, first, second) in [
            ("_gemini_json", "gemini-x", "{\"ok\":true}", None),
            ("_openai_json", "gpt-x", "{\"ok\":true}", None),
            ("_qwen_json", "qwen-x", "{\"ok\":true}", None),
            ("_qwen_json", "qwen-x", "broken", Some("{\"ok\":true}")),
            ("_qwen_json", "qwen-x", "broken", Some("[]")),
            ("_qwen_json", "qwen-x", "[]", None),
        ] {
            let client = mock.call_method0("Mock")?;
            let create = client
                .getattr("chat")?
                .getattr("completions")?
                .getattr("create")?;
            let replies = PyList::new(py, [response(py, first, 3, 4)?])?;
            if let Some(text) = second {
                replies.append(response(py, text, 5, 6)?)?;
            }
            create.setattr("side_effect", replies)?;
            let factory = mock.call_method0("Mock")?;
            factory.setattr("return_value", &client)?;
            let patch = mock
                .getattr("patch")?
                .call_method1("object", (&runtime, "_provider_client", factory))?;
            let args = PyDict::new(py);
            for (key, value) in [("model", model), ("system", "s"), ("user", "u")] {
                args.set_item(key, value)?;
            }
            args.set_item("temperature", 0.1)?;
            if route == "_openai_json" {
                args.set_item("on_partial", py.None())?;
            }
            patch.call_method0("start")?;
            let result = runtime.call_method(route, (), Some(&args));
            patch.call_method0("stop")?;
            let calls = if second.is_some() { 2 } else { 1 };
            assert_eq!(create.getattr("call_count")?.extract::<usize>()?, calls);
            let (input, output) = if calls == 2 { (8, 10) } else { (3, 4) };
            if second == Some("[]") {
                let err = result.unwrap_err();
                assert!(err.is_instance(py, &runtime.getattr("JsonRepairError")?));
                assert_eq!(err.value(py).getattr("tokens_in")?.extract::<i64>()?, input);
                assert_eq!(
                    err.value(py).getattr("tokens_out")?.extract::<i64>()?,
                    output
                );
            } else if first == "[]" {
                assert!(result
                    .unwrap_err()
                    .to_string()
                    .contains("not a JSON object"));
            } else {
                let (obj, i, o): (Bound<'_, PyDict>, i64, i64) = result?.extract()?;
                assert!(obj.get_item("ok")?.unwrap().is_truthy()?);
                assert_eq!((i, o), (input, output));
            }
        }
        Ok(())
    })
}

#[test]
fn model_prefix_dispatch_preserves_provider_arguments() -> PyResult<()> {
    Python::attach(|py| {
        let runtime = py.import("hiob_core.llm_runtime")?;
        let mock = py.import("unittest.mock")?;
        for (model, target) in [
            ("claude-x", "_anthropic_json"),
            ("gemini-x", "_gemini_json"),
            ("qwen-x", "_qwen_json"),
            ("gpt-x", "_openai_json"),
        ] {
            let stub = mock.call_method0("Mock")?;
            let result = PyDict::new(py);
            result.set_item("route", target)?;
            stub.setattr("return_value", (&result, 1, 2))?;
            let args = PyDict::new(py);
            for (k, v) in [
                ("model", model),
                ("system", "system message"),
                ("user", "user message"),
            ] {
                args.set_item(k, v)?;
            }
            let patch = mock
                .getattr("patch")?
                .call_method1("object", (&runtime, target, &stub))?;
            patch.call_method0("start")?;
            let actual = runtime.call_method("llm_json", (), Some(&args));
            patch.call_method0("stop")?;
            let (body, i, o): (Bound<'_, PyDict>, i32, i32) = actual?.extract()?;
            assert!(body.eq(&result)?);
            assert_eq!((i, o), (1, 2));
            assert_eq!(stub.getattr("call_count")?.extract::<i32>()?, 1);
            let kwargs = stub.getattr("call_args")?.getattr("kwargs")?;
            for (k, v) in args.iter() {
                assert!(kwargs.get_item(k)?.eq(v)?);
            }
        }
        Ok(())
    })
}
