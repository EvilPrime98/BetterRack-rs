//! A read-only client for the comic catalog of the [Metron](https://metron.cloud) API.
//!
//! One method call is one page or one record; nothing is cached.
//!
//! ```no_run
//! # async fn run() -> br_metron::Result<()> {
//! let client = br_metron::Client::new("token")?;
//! let filter = br_metron::IssueFilter {
//!     cv_id: Some(1234),
//!     ..Default::default()
//! };
//! for issue in client.issues(&filter).await?.results {
//!     println!("{}", client.issue(issue.id).await?.desc);
//! }
//! # Ok(())
//! # }
//! ```

mod client;
mod error;
mod filters;
mod limits;
mod types;

pub use client::Client;
pub use error::{Error, Result};
pub use filters::*;
pub use types::*;
