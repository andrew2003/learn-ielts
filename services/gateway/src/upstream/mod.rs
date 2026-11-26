//! Calls from the gateway to the services behind it.

pub mod client;
pub mod identity;

pub use client::{ForwardError, UpstreamClient};
pub use identity::{IdentityClient, IdentityError, RevokedItem};
