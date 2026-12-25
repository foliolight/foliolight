// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

export type Theme = 'system' | 'light' | 'dark'

export interface Library {
  id: string
  name: string
  path: string
}

export interface Settings {
  libraries: Library[]
  ui: { theme: Theme; textScale: number; reduceMotion: 'system' | 'always'; chartsAsTables: boolean }
  links: { launch: { allowExtensions: string[]; unknownTypes: 'confirm' | 'block' } }
  export: {
    enabled: boolean
    defaultFormat: 'xlsx' | 'csv'
    defaultValues: 'as-shown' | 'raw'
    aboutFile: boolean
  }
  limits: { maxFileSizeMB: number }
  updates: { check: boolean; asked: boolean }
  comments: { author: string; storeExcerpts: boolean; noticed: string[] }
  openChecks: { fitNotices: boolean; structureCheck: boolean; dismissedFields: string[] }
}

export interface About {
  version: string
  platform: string
  settings: Settings
  locked: string[]
  problems: string[]
  portable: boolean
  readOnly: boolean
  settingsSaved: boolean
}

export interface Version {
  rank: number
  current: boolean
  pinned: boolean
  basis: 'document-date' | 'file-name' | 'modified'
  estimated: boolean
  date: number | null
}

export interface Entry {
  name: string
  displayName: string | null
  path: string
  kind: 'system' | 'folder' | 'document' | 'attachment' | 'link' | 'archive'
  inArchive?: boolean
  type: string | null
  typeLabel: string | null
  size: number
  modified: number | null
  cloudOnly: boolean
  tooLarge: boolean
  version: Version | null
}

export interface Listing {
  path: string
  entries: Entry[]
  more: boolean
  unreadable: number
  orderDiffersFromDisk: boolean
  problems: { at: string; message: string }[]
}

export type Phase =
  | 'opening'
  | 'indexing'
  | 'ready'
  | 'damaged'
  | 'partly-read'
  | 'cancelled'
  | 'failed'

export interface DocumentNotice {
  kind: string
  line?: number
  firstLine?: number
  rows?: number
  lines?: string[]
}

export interface Status {
  session: number
  library: string
  path: string
  name: string
  size: number
  modified: number | null
  phase: Phase
  read: number
  length: number | null
  format: 'JSON' | 'XML' | 'YAML' | 'CSV' | 'XLSX' | null
  oscal: { title: string; version: string } | null
  notices: DocumentNotice[]
  failure: { code: string; detail?: string; line?: number } | null
  sha256: string | null
  finished: boolean
  changedOnDisk: boolean
  inArchive: boolean
}

export type NodeKind =
  | 'object'
  | 'list'
  | 'text'
  | 'number'
  | 'boolean'
  | 'null'
  | 'element'
  | 'attribute'
  | 'content'

export interface Node {
  id: number
  line: number
  step: string
  name: string | null
  kind: NodeKind
  preview: string | null
  shortened: boolean
  children: number | null
  attributes: [string, string][]
  /** The first short value inside, to tell list items apart. */
  hint: { name: string; text: string } | null
}

export interface Step {
  address: string
  index: number
  node: Node
}

export interface Hit {
  offset: number
  line: number
  context: string
  from: number
  length: number
}

export interface Picture {
  type: string
  data: string
  bytes: number
  width: number | null
  height: number | null
}

/** A file in a library. */
export interface Place {
  library: string
  path: string
}
