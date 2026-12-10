// SPDX-License-Identifier: Apache-2.0
//! The desktop adapter without any window: data folder, sidecar, request queue, view state.

pub mod folder;
pub mod session;
pub mod sidecar;
pub mod temp;
pub mod verdict;

/// The core this build bundles; the sidecar's handshake confirms it.
pub const CORE_VERSION: &str = "0.4.2";
