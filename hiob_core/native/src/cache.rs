use sha2::{Digest, Sha256};

pub fn cache_key(model: &str, system: &str, user: &str, temperature: Option<f64>) -> String {
    let mut digest = Sha256::new();
    for value in [model, system, user] {
        digest.update((value.len() as u64).to_be_bytes());
        digest.update(value.as_bytes());
    }
    if let Some(temp) = temperature {
        digest.update(temp.to_be_bytes());
    }
    format!("llm:v2:{:x}", digest.finalize())
}

#[cfg(feature = "python")]
pub mod sdk {
    use pyo3::{exceptions::PyException, prelude::*, types::PyDict};

    fn log(py: Python<'_>, msg: String) -> PyResult<()> {
        py.import("builtins")?.call_method1("print", (msg,))?;
        Ok(())
    }
    #[pyfunction(signature=(*,system,user,model,ttl_s=3600,temperature=None))]
    fn llm_json_cached<'p>(
        py: Python<'p>,
        system: &str,
        user: &str,
        model: &str,
        ttl_s: i64,
        temperature: Option<f64>,
    ) -> PyResult<Bound<'p, PyAny>> {
        let key = super::cache_key(model, system, user, temperature);
        let json = py.import("json")?;
        let mut redis = None;
        let cached = (|| -> PyResult<Option<Bound<'p, PyAny>>> {
            let client = py.import("infra")?.getattr("redis_client")?;
            redis = Some(client.clone());
            let value = client.call_method1("cache_get", (&key,))?;
            if value.is_none() {
                return Ok(None);
            }
            let entry = json.call_method1("loads", (value,))?;
            Ok(Some(entry.get_item("result")?))
        })();
        match cached {
            Ok(Some(result)) => {
                log(
                    py,
                    format!("[cache] HIT key={} (model={model})", &key[7..23]),
                )?;
                return Ok((result, 0, 0).into_pyobject(py)?.into_any());
            }
            Err(e) if e.is_instance_of::<PyException>(py) => log(
                py,
                format!("[cache] GET error ({})", e.get_type(py).name()?),
            )?,
            Err(e) => return Err(e),
            Ok(None) => (),
        }
        let request = PyDict::new(py);
        request.set_item("system", system)?;
        request.set_item("user", user)?;
        request.set_item("model", model)?;
        request.set_item("temperature", temperature)?;
        let result =
            py.import("hiob_core.llm_runtime")?
                .call_method("llm_json", (), Some(&request))?;
        log(
            py,
            format!("[cache] MISS key={} (model={model})", &key[7..23]),
        )?;
        if let Some(client) = redis {
            let write = (|| -> PyResult<()> {
                let entry = PyDict::new(py);
                for (idx, key) in ["result", "_tok_in", "_tok_out"].iter().enumerate() {
                    entry.set_item(key, result.get_item(idx)?)?;
                }
                let payload = json.call_method1("dumps", (entry,))?;
                let options = PyDict::new(py);
                options.set_item("ttl_s", ttl_s)?;
                client.call_method("cache_set", (key, payload), Some(&options))?;
                Ok(())
            })();
            if let Err(e) = write {
                if !e.is_instance_of::<PyException>(py) {
                    return Err(e);
                }
                log(
                    py,
                    format!("[cache] SET error ({})", e.get_type(py).name()?),
                )?;
            }
        }
        Ok(result)
    }
    pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
        m.add_function(wrap_pyfunction!(llm_json_cached, m)?)
    }
}

#[cfg(test)]
mod tests {
    use super::cache_key;
    #[test]
    fn distinct_prompt_boundaries_and_sampling_options() {
        let k = cache_key("m", "a:b", "c", None);
        assert_ne!(k, cache_key("m", "a", "b:c", None));
        assert_ne!(k, cache_key("m", "a:b", "c", Some(0.0)));
        assert_ne!(
            cache_key("m", "a:b", "c", Some(0.0)),
            cache_key("m", "a:b", "c", Some(0.8))
        );
        assert_eq!(k, cache_key("m", "a:b", "c", None));
    }
}
