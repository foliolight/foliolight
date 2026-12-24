// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! The Foliolight core. It knows about formats and structure, never about any
//! particular program: program formats are data in packs.

#![cfg_attr(test, allow(clippy::unwrap_used))]

pub mod archive;
pub mod comments;
pub mod compare;
pub mod condition;
pub mod config;
pub mod dataset;
pub mod dates;
pub mod detect;
pub mod document;
pub mod error;
pub mod export;
pub mod fpath;
pub mod header;
pub mod launch;
pub mod library;
pub mod limits;
pub mod open;
pub mod oscal;
pub mod pack;
pub mod pack_folder;
pub mod parsers;
pub mod paths;
pub mod source;
pub mod structure;
pub mod tree;
pub mod trust;
pub mod versions;
pub mod view;
pub mod workbook;
pub mod xsd;
pub mod yaml_write;

pub use error::{ReadError, Reason};
pub use limits::Limits;
