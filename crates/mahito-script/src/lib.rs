//! Mahito's script engine.
//!
//! A script is Psychoscript: confined JavaScript with no file, network or process access of its
//! own. What it works on is a [`Host`]: Mahito's own modeller, or a running Fusion. What it may
//! reach there is decided by [`policy`], and how much it may do by the limits of the run.

pub mod builtins;
mod clock;
mod engine;
pub mod host;
mod modules;
pub mod policy;

pub use clock::now;
pub use engine::{Job, Options, edit, execute};
pub use host::{Class, Failure, Host, Kind, Method, Object, Prop, Value};
pub use modules::open;
