//! The Python boundary carries the catalog and the same JSON envelopes as `mw request`.

#[pyo3::pymodule]
mod _native {
    use mw_engine::{Options, Response};
    use pyo3::{exceptions::PyRuntimeError, prelude::*};
    use std::path::PathBuf;

    #[pyfunction]
    fn catalog() -> PyResult<String> {
        let registry = mw_engine::registry().map_err(PyRuntimeError::new_err)?;
        Ok(format!(
            "{}\n",
            serde_json::to_string(&registry).map_err(|e| PyRuntimeError::new_err(e.to_string()))?
        ))
    }

    #[pyclass]
    struct Engine(mw_engine::Engine);

    #[pymethods]
    impl Engine {
        #[new]
        #[pyo3(signature = (project, helper=None))]
        fn new(py: Python<'_>, project: PathBuf, helper: Option<PathBuf>) -> PyResult<Self> {
            py.detach(|| mw_engine::Engine::open(project, Options { helper }))
                .map(Self)
                .map_err(PyRuntimeError::new_err)
        }

        fn handle(&mut self, py: Python<'_>, request: &str) -> PyResult<String> {
            py.detach(|| {
                let reply = match serde_json::from_str(request) {
                    Ok(request) => self.0.handle(request),
                    Err(error) => Response::invalid(request.as_bytes(), error),
                };
                serde_json::to_string(&reply)
            })
            .map_err(|e| PyRuntimeError::new_err(e.to_string()))
        }
    }
}
