// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import type { Recognition } from './view-types'

export interface Pending {
  systems: { path: string; name: string; folders: string[]; newSystem: boolean }[]
}

export interface ReviewView {
  id: string
  name: string
}

export interface ReviewRow {
  id: number
  system: string
  systemName: string
  /** Below the system folder. Empty for files directly in it. */
  folder: string
  /** The first file, from the library root. */
  path: string
  /** A few of the file names. */
  names: string[]
  count: number
  status: 'matches' | 'looks-like' | 'not-recognized' | 'skipped'
  reason: 'rules-only' | 'unreadable' | 'too-large' | 'cloud-only' | null
  views: ReviewView[]
  recognition: Recognition | null
  decided: { use: ReviewView | null } | null
}

export interface ReviewState {
  job: number
  running: boolean
  cancelled: boolean
  checked: number
  total: number
  /** Files left out because there are too many. */
  left: number
  rows: ReviewRow[]
  views: ReviewView[]
}
