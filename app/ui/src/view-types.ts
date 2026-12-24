// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

export type Json = null | boolean | number | string | Json[] | { [name: string]: Json }

/** A condition as the core reads it, such as `{ field: 'overdue', equals: 'true' }`. */
export type Filter = { [name: string]: Json }

export type Tone = 'neutral' | 'success' | 'warning' | 'danger' | 'info'

/** How a value is written on screen. */
export interface Shape {
  format: string
  labels: [string, string][]
  badges: [string, Tone][]
}

/** The values stand for items in another file of the same system. */
export interface CrossLink {
  label: string
  documentType: string
  samePeriod: boolean
  idKind: string
  /** The view whose keys name the records there. */
  view: string | null
}

export interface Shown extends Shape {
  label: string
  path?: string
  link?: CrossLink
}

export interface Filled extends Shown {
  values: Json[]
}

export interface Column extends Shape {
  field: string
  label: string
  width: 'narrow' | 'normal' | 'wide'
}

export interface Widget {
  type: 'tile' | 'bar' | 'stacked-bar' | 'donut' | 'matrix' | 'timeline' | 'table'
  label: string
  note: string
  tone: Tone
  filter: Filter | null
  ofTotal: boolean
  group: string | null
  then?: string | null
  labels: [string, string][]
  thenLabels: [string, string][]
  columns: Column[]
  span: number
}

export interface Section {
  id: string
  label: string
  collapsed: boolean
  emptyText: string
  dataset: string | null
  filter: Filter | null
  layout: 'group' | 'fields' | 'cards' | 'table' | 'dashboard' | 'list' | 'tree' | 'text'
  sections: Section[]
  fields?: Shown[]
  columns?: Column[] | number
  widgets?: Widget[]
  detail?: Shown[]
  sort?: [string, boolean] | null
  groupBy?: string | null
  filters?: string[]
  format?: string
}

export interface Page {
  id: string
  label: string
  sections: Section[]
}

export interface Field {
  id: string
  label: string
  type: 'text' | 'number' | 'boolean' | 'date'
}

export interface Dataset {
  id: string
  label: string
  key: string | null
  fields: Field[]
}

export interface ViewAbout {
  id: string
  name: string
  description: string
  version: string
  pack: string | null
  own: boolean
  trust: 'built-in' | 'signed' | 'pinned' | 'unsigned'
}

export interface Fit {
  outcome: 'fits' | 'differs' | 'does-not-fit'
  missing: string[]
  blank: string[]
  new: { name: string; label: string }[]
}

export interface ViewAnswer {
  about: ViewAbout
  title: Json
  layout: { summary: Filled[]; pages: Page[] }
  datasets: Dataset[]
  fit: Fit
}

export interface Difference {
  kind: 'missing' | 'wrong-type' | 'unknown'
  field: string
  found?: string
}

export interface Issue {
  address: string
  line: number
  message: string
}

export interface Recognition {
  result: 'matches' | 'looks-like' | 'not-recognized'
  formats: { id: string; name: string; differences: Difference[] }[]
  partial: boolean
  otherVersion: string | null
  issues: Issue[]
}

/**
 * The view pack a provider shipped with the package: its views made for this
 * file, or why they are not offered.
 */
export type Provided =
  | {
      folder: string
      name: string
      publisher: string
      /** The name a key is trusted for. */
      namespace: string
      trust: string
      views: ViewAbout[]
      refused?: undefined
    }
  | { folder: string; refused: string; detail: string | null; views?: undefined }

export interface ViewsAnswer {
  provided: Provided | null
  recognition: Recognition
  /** The format whose published structure the file can be compared with. */
  check: string | null
  /** Views made for this kind of file, best first. */
  matching: string[]
  all: ViewAbout[]
  bound: { view: string; pattern: string | null; installed: boolean } | null
  canBind: boolean
  /** A table of every column of a CSV file, which needs no view. */
  plain: string | null
}

export interface Group {
  kind: 'value' | 'other' | 'not-stated' | 'unreadable'
  value: string
  rows: number
  measure: number | null
  filter: Filter
  parts: Group[]
}

/** Not stated is null. A value of the wrong type is marked. */
export type Cell = string | null | { unreadable: string }

export interface Row {
  row: number
  line: number
  cells: Cell[]
}

export interface Rows {
  total: number
  all: number
  /** Where the record that was asked about is among these. Null when it is left out. */
  at?: number | null
  rows: Row[]
}

/** A part of a view that holds a place in the file. */
export interface Place {
  kind: 'title' | 'summary' | 'item' | 'heading' | 'row'
  page?: string
  section?: string
  item?: number
  row?: number
  /** Whether a column shows it. */
  column?: boolean
  /** Which field shows it: of the details, for a record. */
  field?: number | null
  /** False when the part holds the place but leaves it out. */
  shown: boolean
}

export interface WidgetAnswer {
  rows: number
  total: number
  measure?: number | null
  groups?: Group[]
  left?: { groups: number; rows: number }
  counts?: boolean
  table?: Row[]
}

export interface RecordAnswer {
  row: number
  title: Cell
  line: number
  address: string
  fields: Filled[]
}

export interface Check {
  name: string
  /** Where the structure is published. Shown, never opened. */
  source: string
  issues: Issue[]
  more: boolean
  sampled: boolean
  partial: boolean
}
