//! Core of the `rmv` CLI and MCP server: configuration, the access key,
//! bounded retries, stop resolution and the status of connections.

pub mod agent;
mod alert;
pub mod config;
mod convert;
pub mod dirs;
mod error;
pub mod model;
pub mod modes;
pub mod resolve;
pub mod retry;
mod service;
pub mod status;
pub mod time;
mod trip;
pub mod version;

pub use config::{Config, Settings};
pub use error::Error;
pub use service::{Clock, DeparturesQuery, MAX_DEPARTURES, MAX_STOPS, Rmv, StopsQuery};
pub use status::{Realtime, Reason, Side, Status};
pub use trip::{MAX_CONNECTIONS, TripQuery};
