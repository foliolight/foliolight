// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

/// Safety limits for untrusted files. Defaults come from the parsers spec.
#[derive(Debug, Clone)]
pub struct Limits {
    pub max_file_bytes: u64,
    pub max_depth: usize,
    pub max_string_bytes: u64,
    pub max_name_bytes: usize,
    pub max_attributes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_file_bytes: 512 * 1024 * 1024,
            max_depth: 256,
            max_string_bytes: 64 * 1024 * 1024,
            max_name_bytes: 1024,
            max_attributes: 1024,
        }
    }
}
