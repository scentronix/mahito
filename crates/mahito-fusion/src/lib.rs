//! Mahito inside Autodesk Fusion, as the Python module `_mahito`.
//!
//! Fusion loads an add-in as Python, so `addin/Mahito/Mahito.py` is, and all it does is call `start`
//! and `stop` here. This listens for requests, and runs scripts against Fusion's API with the same
//! engine that runs them against Mahito's own modeller.

mod addin;
mod host;
mod reflect;
mod run;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use pyo3::prelude::*;

use addin::Addin;

/// The one that runs. Fusion can stop an add-in and start it again, and the module stays loaded.
static RUNNING: Mutex<Option<Arc<Addin>>> = Mutex::new(None);

fn running() -> MutexGuard<'static, Option<Arc<Addin>>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Starts the add-in, unless it runs. `Mahito.py` notes what goes wrong where `ma` finds it.
#[pyfunction]
fn start(py: Python<'_>) -> PyResult<()> {
    if running().is_none() {
        let addin = Addin::start(py)?;
        *running() = Some(addin);
        let _ = std::fs::remove_file(mahito_link::home().join("addin-error.txt"));
    }
    Ok(())
}

#[pyfunction]
fn stop(py: Python<'_>) {
    let addin = running().take();
    if let Some(addin) = addin {
        addin.stop(py);
    }
}

#[pymodule]
fn _mahito(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(start, m)?)?;
    m.add_function(wrap_pyfunction!(stop, m)?)?;
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}
