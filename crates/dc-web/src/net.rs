//! The HTTP client behind every API call. The static demo swaps it for one
//! that answers from recordings, so the code above it is the same in both.

#[cfg(not(feature = "static-demo"))]
pub use gloo_net::http::{Request, Response};

#[cfg(feature = "static-demo")]
pub use crate::replay::client::{Request, Response};
