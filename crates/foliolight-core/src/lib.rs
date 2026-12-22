// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! The Foliolight core. It knows about formats and structure, never about any
//! particular program: program formats are data in packs.

#![cfg_attr(test, allow(clippy::unwrap_used))]

pub mod detect;
pub mod error;
pub mod limits;
pub mod open;
pub mod parsers;

pub use error::{ReadError, Reason};
pub use limits::Limits;
