//! `standardize` over a core handle and an optional postal handle; the parser is
//! a Python callable, called only for text the rules read through it.
use crate::{Geocoder, coded_error, error, value_to_python};
use pyo3::{
    exceptions::{PyTypeError, PyValueError},
    prelude::*,
    types::{PyDict, PyList, PyString, PyTuple},
};
use thereabouts_core::{Error, standardize as core};

fn options(
    level: &str,
    resolution: i64,
    country: Option<&str>,
    prefer: Option<&str>,
) -> PyResult<core::Options> {
    core::Options::new(level, resolution, country, prefer)
        .map_err(|e| PyValueError::new_err(e.to_string()))
}
/// Check the public options; raises `ValueError` as a call would.
#[pyfunction]
#[pyo3(signature=(level, resolution, country=None, prefer=None))]
fn standardize_options(
    level: &str,
    resolution: i64,
    country: Option<&str>,
    prefer: Option<&str>,
) -> PyResult<()> {
    options(level, resolution, country, prefer).map(|_| ())
}
/// Whether a call would ask the parser to read this text.
#[pyfunction]
#[pyo3(signature=(text))]
fn standardize_needs_parser(text: Option<&str>) -> bool {
    core::needs_parser(text)
}
/// The ISO 3166-2 code of a data subdivision code and name, or None.
#[pyfunction]
#[pyo3(signature=(code, name=None, country=None))]
fn standardize_iso_3166_2(code: &str, name: Option<&str>, country: Option<&str>) -> Option<String> {
    core::iso_3166_2(code, name, country)
}
/// `(label, value)` pairs from an iterable of two-item tuples or lists of
/// strings; anything else is a `ValueError`, as the Python reference raised.
pub(crate) fn parts(value: &Bound<'_, PyAny>) -> PyResult<Vec<core::Part>> {
    let bad = || PyValueError::new_err("A parser returns (label, value) pairs of strings");
    if value.is_instance_of::<PyString>() || value.is_instance_of::<PyDict>() {
        return Err(bad());
    }
    value
        .try_iter()?
        .map(|item| {
            let item = item?;
            let pair = item.is_instance_of::<PyTuple>() || item.is_instance_of::<PyList>();
            if !pair || item.len()? != 2 {
                return Err(bad());
            }
            let text = |i: usize| item.get_item(i)?.extract::<String>().map_err(|_| bad());
            Ok((text(0)?, text(1)?))
        })
        .collect()
}
/// One record as the `to_dict()` tree; with `explain`, `(record, rules' answer)`.
#[pyfunction]
#[pyo3(signature=(core_pack, postal_pack, text, structured, parser, level, resolution, country=None, prefer=None, fallback=true, explain=false))]
#[allow(clippy::too_many_arguments)] // Mirrors the keyword options of the Python API.
#[allow(clippy::needless_pass_by_value)] // PyO3 owns the extracted values.
fn standardize(
    py: Python<'_>,
    core_pack: &Geocoder,
    postal_pack: Option<&Geocoder>,
    text: Option<&str>,
    structured: Vec<(String, String)>,
    parser: Option<Py<PyAny>>,
    level: &str,
    resolution: i64,
    country: Option<&str>,
    prefer: Option<&str>,
    fallback: bool,
    explain: bool,
) -> PyResult<Py<PyAny>> {
    let mut opts = options(level, resolution, country, prefer)?;
    opts.fallback = fallback;
    let core_pack = core_pack.pack(py)?;
    let postal_pack = postal_pack.map(|p| p.pack(py)).transpose()?;
    let packs = core::Packs {
        core: &core_pack,
        postal: postal_pack.as_deref(),
    };
    let request = core::Request {
        text,
        parts: &structured,
    };
    let mut failure: Option<PyErr> = None;
    // The first name lookup builds the city-name index, so the rules run detached and
    // only the parser call takes the interpreter back.
    let result = py.detach(|| {
        let mut call = |text: &str| -> thereabouts_core::Result<Vec<core::Part>> {
            let parsed = parser.as_ref().map_or_else(
                || Ok(vec![]),
                |p| Python::attach(|py| parts(&p.bind(py).call1((text,))?)),
            );
            parsed.map_err(|e| {
                failure = Some(e);
                Error::Internal("parser failed".into())
            })
        };
        let parse: Option<core::Parse<'_>> = if parser.is_some() {
            Some(&mut call)
        } else {
            None
        };
        core::standardize_explained(&packs, &request, parse, &opts)
    });
    if let Some(e) = failure {
        return Err(e);
    }
    let (record, flat) = result.map_err(|e| match e {
        Error::Input(message) if !core::is_limit(&message) => PyTypeError::new_err(message),
        Error::Missing => coded_error(py, "data_not_installed", "thereabouts data install postal"),
        e => error(py, &e),
    })?;
    let record = serde_json::to_value(record).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let record = value_to_python(py, &record)?;
    if !explain {
        return Ok(record);
    }
    let flat = value_to_python(py, &flat)?;
    Ok(PyTuple::new(py, [record, flat])?.into_any().unbind())
}
pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(standardize, module)?)?;
    module.add_function(wrap_pyfunction!(standardize_options, module)?)?;
    module.add_function(wrap_pyfunction!(standardize_needs_parser, module)?)?;
    module.add_function(wrap_pyfunction!(standardize_iso_3166_2, module)?)?;
    Ok(())
}
