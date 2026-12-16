// SPDX-License-Identifier: GPL-3.0-or-later
//! Nodewright networking (ADRs 0004, 0005, 0007, 0008).
//!
//! - [`server`]: the authoritative game server, embeddable in a client.
//! - [`link`]: the client side of a connection, local or over QUIC.
//! - [`tls`]: self-signed certificates and fingerprint pinning.
//! - [`discovery`]: mDNS adverts and browsing on the LAN.

pub mod discovery;
pub mod link;
pub mod server;
pub mod tls;

pub use link::{Link, LinkEvent, RemoteLink, connect, reconnect};
pub use server::{LocalLink, PAUSED, SeatKind, ServerConfig, ServerHandle, start};
pub use tls::Fingerprint;

/// The UDP port games listen on by default.
pub const DEFAULT_PORT: u16 = 47_420;
