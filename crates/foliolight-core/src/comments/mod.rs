// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Review comments, kept in one file beside the documents they are about.
//! They are attached to what a place *is*, so that they are found again in the
//! next version of a document.

mod anchor;
mod fingerprint;
mod share;
mod store;

pub use anchor::{Anchor, Finder, Keyed, Kind, Made, Resolved, State, make, pointer};
pub use fingerprint::{excerpt, fingerprint};
pub use share::{Shared, to_csv, to_json, to_markdown};
pub use store::{
    API_VERSION, Comment, MAX_BYTES, MAX_TEXT, Scope, Seen, Severity, Status, Store, StoreError,
    new_id,
};
