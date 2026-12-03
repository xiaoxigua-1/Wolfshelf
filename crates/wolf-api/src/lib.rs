//! A Rust client for the [Wolf](https://github.com/games-on-whales/wolf) game
//! streaming server API (v0.1).
//!
//! Supports HTTP and UNIX-socket transports and implements every documented
//! endpoint. See `docs/wolf-api.md` in the Wolfshelf repository for the API
//! reference this crate is based on.

mod client;
pub mod models;

pub use client::{Client, ClientBuilder, Error};
pub use models::*;
