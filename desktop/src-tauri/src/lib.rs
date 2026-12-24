// SPDX-License-Identifier: Apache-2.0
//! The desktop adapter without any window: data folder, sidecar, request queue, view state.

pub mod folder;
pub mod session;
pub mod sidecar;
pub mod temp;
pub mod verdict;

/// The core this build bundles, shown until the sidecar reports its own version.
pub const CORE_VERSION: &str = "0.6.0";
