// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import type { Json } from './view-types'

/**
 * Changes to a view in the making. It is the content of a view file, so what
 * the builder does not know about stays as it was.
 */
export type Obj = { [name: string]: Json }

export interface Draft {
  view: Obj
  notes: { [at: string]: string }
  partial: boolean
  /** The view this one is a changed copy of. */
  base: string | null
  /** One of the user's own views is being changed. */
  own: boolean
  /** Fields of the file that were just added. */
  added: number
}

/** A field that the records of a list have. */
export interface FieldFound {
  path: string
  label: string
  field: Obj
  shown: Obj
  records: number
  of: number
}

export interface Mistake {
  at: string
  message: string
}

export type Place = 'column' | 'details' | 'hidden'

export const text = (value: Json | undefined): string => (typeof value === 'string' ? value : '')

export const objects = (value: Json | undefined): Obj[] => (Array.isArray(value) ? (value as Obj[]) : [])

const isObject = (value: Json | undefined): value is Obj =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

export const object = (value: Json | undefined): Obj => (isObject(value) ? value : {})

/** A changed copy. The view given stays as it is, which makes undo simple. */
export function edit(view: Obj, change: (copy: Obj) => void): Obj {
  const copy = structuredClone(view)
  change(copy)
  return copy
}

/** Small letters, digits and dashes, and not one of those used. */
export function newId(name: string, used: string[]): string {
  const parts = name.toLowerCase().match(/[a-z0-9]+/g) ?? ['part']
  const base = parts.join('-').slice(0, 60)
  let id = base
  for (let n = 2; used.includes(id); n += 1) id = `${base}-${n}`
  return id
}

/** The pages, or the one page that a view without pages has. */
export function pagesOf(view: Obj): Obj[] {
  const pages = objects(view.pages)
  return pages.length > 0 ? pages : [view]
}

export const sectionsOf = (holder: Obj): Obj[] => objects(holder.sections)

function each(sections: Obj[], visit: (section: Obj, among: Obj[], at: number) => boolean): boolean {
  return sections.some((s, i) => visit(s, sections, i) || each(sectionsOf(s), visit))
}

export function allSections(view: Obj): Obj[] {
  const found: Obj[] = []
  for (const page of pagesOf(view)) {
    each(sectionsOf(page), (s) => {
      found.push(s)
      return false
    })
  }
  return found
}

/** A section with the list it is in. */
export function find(view: Obj, id: string): { section: Obj; among: Obj[]; at: number; page: Obj } | null {
  for (const page of pagesOf(view)) {
    let found: { section: Obj; among: Obj[]; at: number; page: Obj } | null = null
    each(sectionsOf(page), (section, among, at) => {
      if (section.id !== id) return false
      found = { section, among, at, page }
      return true
    })
    if (found) return found
  }
  return null
}

export function removeSection(view: Obj, id: string): Obj {
  return edit(view, (v) => {
    const found = find(v, id)
    found?.among.splice(found.at, 1)
  })
}

/** Put back a section from `from`, near where it was. */
export function restoreSection(view: Obj, from: Obj, id: string): Obj {
  const before = find(from, id)
  if (!before || find(view, id)) return view
  return edit(view, (v) => {
    const section = structuredClone(before.section)
    // What was inside may have moved elsewhere since.
    if (section.sections) {
      section.sections = sectionsOf(section).filter((s) => !find(v, text(s.id)))
    }
    const earlier = before.among.slice(0, before.at).toReversed()
    for (const near of earlier) {
      const found = find(v, text(near.id))
      if (found) {
        found.among.splice(found.at + 1, 0, section)
        return
      }
    }
    const page = pagesOf(v).find((p) => p.id === before.page.id) ?? pagesOf(v)[0]
    if (page) page.sections = [section, ...sectionsOf(page)]
  })
}

/** Move an item of a list by one place. */
export function moved<T>(list: T[], at: number, by: number): T[] {
  const to = at + by
  if (to < 0 || to >= list.length) return list
  const copy = [...list]
  const [item] = copy.splice(at, 1)
  if (item !== undefined) copy.splice(to, 0, item)
  return copy
}

export function moveSection(view: Obj, id: string, by: number): Obj {
  return edit(view, (v) => {
    const found = find(v, id)
    if (found) found.among.splice(0, found.among.length, ...moved(found.among, found.at, by))
  })
}

export function moveToPage(view: Obj, id: string, page: string): Obj {
  return edit(view, (v) => {
    const found = find(v, id)
    const to = objects(v.pages).find((p) => p.id === page)
    if (!found || !to || found.page === to) return
    found.among.splice(found.at, 1)
    to.sections = [...sectionsOf(to), found.section]
  })
}

const pageIds = (view: Obj) => objects(view.pages).map((p) => text(p.id))
const sectionIds = (view: Obj) => allSections(view).map((s) => text(s.id))

/** A view without pages gets one, so that another can stand beside it. */
function withPages(view: Obj) {
  if (objects(view.pages).length > 0) return
  view.pages = [{ id: 'contents', label: 'Contents', sections: view.sections ?? [] }]
  delete view.sections
}

export function addPage(view: Obj, label: string): Obj {
  return edit(view, (v) => {
    withPages(v)
    v.pages = [...objects(v.pages), { id: newId(label, pageIds(v)), label, sections: [] }]
  })
}

/** Only an empty page can go, so nothing is lost with it. */
export function removePage(view: Obj, id: string): Obj {
  return edit(view, (v) => {
    v.pages = objects(v.pages).filter((p) => p.id !== id || sectionsOf(p).length > 0)
  })
}

export const datasetOf = (view: Obj, id: Json | undefined): Obj | null =>
  objects(view.datasets).find((d) => d.id === id) ?? null

export interface FieldInfo {
  id: string
  label: string
  type: string
  /** A category worked out from other fields. */
  derived: boolean
}

const infos = (value: Json | undefined, derived: boolean): FieldInfo[] =>
  Object.entries(object(value)).map(([id, field]) => ({
    id,
    label: text(object(field).label) || id,
    type: derived ? 'text' : text(object(field).type) || 'text',
    derived,
  }))

/** Fields of a dataset, with the categories worked out from them. */
export function fieldsOf(dataset: Obj | null): FieldInfo[] {
  return dataset ? [...infos(dataset.fields, false), ...infos(dataset.derived, true)] : []
}

/** Reads the same place in a record. */
function isSame(field: Obj, found: FieldFound): boolean {
  if (field.column !== undefined) return field.column === found.field.column
  const path = text(field.path)
  return path !== '' && [found.path, found.field.path, found.shown.path].includes(path)
}

export function fieldId(dataset: Obj | null, found: FieldFound): string | null {
  const fields = Object.entries(object(dataset?.fields))
  return fields.find(([, f]) => isSame(object(f), found))?.[0] ?? null
}

const isColumn = (column: Obj, id: string | null, found: FieldFound) =>
  column.field === undefined ? isSame(column, found) : column.field === id

export function placeOf(view: Obj, section: Obj, found: FieldFound): Place {
  const id = fieldId(datasetOf(view, section.dataset), found)
  if (objects(section.columns).some((c) => isColumn(c, id, found))) return 'column'
  return objects(object(section.detail).fields).some((f) => isSame(f, found)) ? 'details' : 'hidden'
}

const isOneStep = (path: string) => !path.replaceAll(/"[^"]*"/g, '').includes('/')

/** Show a field as a column, in the details of a record only, or not at all. */
export function setPlace(view: Obj, section: string, all: FieldFound[], found: FieldFound, place: Place): Obj {
  return edit(view, (v) => {
    const table = find(v, section)?.section
    const dataset = datasetOf(v, table?.dataset)
    if (!table || !dataset) return
    let id = fieldId(dataset, found)
    const columns = objects(table.columns)
    const known = fieldsOf(dataset).map((f) => f.id)
    // Without a list of details the columns are what is shown there.
    if (!isObject(table.detail) && place !== 'column') {
      const shown = all.filter((f) => columns.some((c) => isColumn(c, fieldId(dataset, f), f)))
      table.detail = { fields: shown.map((f) => f.shown) }
    }
    const others = columns.filter((c) => !isColumn(c, id, found))
    if (place === 'column') {
      if (id === null) {
        id = newId(found.label, known)
        dataset.fields = { ...object(dataset.fields), [id]: found.field }
      }
      const format = text(found.shown.format)
      const column: Obj = { field: id }
      if (format && format !== 'list' && format !== 'markdown') column.format = format
      if (others.length === columns.length) table.columns = [...columns, column]
    } else {
      table.columns = others
      const gone = (value: Json | undefined) => value === id
      table.filters = objects(table.filters).filter((f) => !gone(f.field))
      if (objects(table.filters).length === 0) delete table.filters
    }
    if (isObject(table.detail)) {
      const rest = objects(table.detail.fields).filter((f) => !isSame(f, found))
      const had = rest.length < objects(table.detail.fields).length
      if (place === 'hidden') table.detail.fields = rest
      else if (!had) table.detail.fields = [...rest, found.shown]
    }
    // A hidden field is not reported as new.
    const whole = `${text(dataset.source)}/${found.path}`
    const hidden = (Array.isArray(v.hidden) ? v.hidden : []).filter((h) => h !== whole)
    if (place === 'hidden' && isOneStep(found.path) && found.field.column === undefined) hidden.push(whole)
    if (hidden.length > 0) v.hidden = hidden
    else delete v.hidden
  })
}

/** How else a section can be shown, with the words for it. */
export function layoutsFor(section: Obj): [string, string][] {
  const all: Record<string, string> = {
    fields: 'Labels and values',
    table: 'Table',
    cards: 'Cards',
    tree: 'Outline',
    list: 'List',
    text: 'Text',
    dashboard: 'Charts',
  }
  const layout = text(section.layout)
  const options = {
    table: ['table', 'cards', 'tree'],
    fields: ['fields', 'cards', 'tree'],
    list: ['list', 'tree'],
    text: ['text', 'tree'],
  }[layout] ?? [layout]
  return options.map((o) => [o, all[o] ?? o])
}

/** Show a section another way. What the old way knew is kept by the caller. */
export function setLayout(view: Obj, id: string, layout: string): Obj {
  return edit(view, (v) => {
    const found = find(v, id)
    if (!found || found.section.layout === layout) return
    const old = found.section
    const dataset = datasetOf(v, old.dataset)
    const fields = Object.values(object(dataset?.fields)).map(object)
    const shown = objects(old.fields).length > 0 ? objects(old.fields) : objects(object(old.detail).fields)
    const fresh: Obj = {
      id: old.id ?? id,
      label: old.label ?? '',
      source: old.source ?? dataset?.source ?? '/',
      layout,
    }
    if (layout === 'cards' || layout === 'fields') {
      fresh.fields = shown.length > 0
        ? shown
        : fields
            .map((f): Obj => ({ path: f.path ?? `"${text(f.column)}"`, label: f.label ?? '' }))
            .slice(0, 200)
    }
    if (old.sections) fresh.sections = old.sections
    found.among[found.at] = fresh
  })
}

// Categories worked out from other fields.

export interface Test {
  word: string
  label: string
  /** What the user gives: nothing, one value, or a day. */
  needs: 'nothing' | 'value' | 'bound'
}

export const TESTS: Test[] = [
  { word: 'equals', label: 'is', needs: 'value' },
  { word: 'notEquals', label: 'is not', needs: 'value' },
  { word: 'contains', label: 'contains', needs: 'value' },
  { word: 'exists', label: 'is stated', needs: 'nothing' },
  { word: 'missing', label: 'is not stated', needs: 'nothing' },
  { word: 'before', label: 'is less than or before', needs: 'bound' },
  { word: 'after', label: 'is more than or after', needs: 'bound' },
]

export interface Simple {
  field: string
  test: string
  value: string
}

/** The tests of a condition the editor can show, or null for others. */
export function simpleTests(condition: Json | undefined): Simple[] | null {
  if (!isObject(condition)) return []
  if (Array.isArray(condition.all) && Object.keys(condition).length === 1) {
    const parts = condition.all.map((c) => simpleTests(c))
    return parts.some((p) => p === null || p.length !== 1) ? null : (parts.flat() as Simple[])
  }
  const { field, ...tests } = condition
  const [test, more] = Object.entries(tests)
  if (typeof field !== 'string' || !test || more) return null
  const known = TESTS.find((t) => t.word === test[0])
  if (!known || (typeof test[1] === 'object' && test[1] !== null)) return null
  if (known.needs === 'nothing' && test[1] !== true) return null
  return [{ field, test: known.word, value: known.needs === 'nothing' ? '' : String(test[1]) }]
}

export function fromTests(tests: Simple[]): Obj {
  const all = tests.map(({ field, test, value }): Obj => {
    const needs = TESTS.find((t) => t.word === test)?.needs
    const number = value.trim() !== '' && !Number.isNaN(Number(value))
    const given = needs === 'nothing' ? true : needs === 'bound' && number ? Number(value) : value
    return { field, [test]: given }
  })
  return all.length === 1 && all[0] ? all[0] : { all }
}

/** Every field id a condition names. */
function namesIn(condition: Json | undefined): string[] {
  if (Array.isArray(condition)) return condition.flatMap((c) => namesIn(c))
  if (!isObject(condition)) return []
  const own = typeof condition.field === 'string' ? [condition.field] : []
  return [...own, ...['all', 'any', 'not'].flatMap((k) => namesIn(condition[k]))]
}

export function addCategory(view: Obj, dataset: string, label: string): Obj {
  return edit(view, (v) => {
    const found = datasetOf(v, dataset)
    const first = fieldsOf(found).find((f) => !f.derived)
    if (!found || !first) return
    const id = newId(label, fieldsOf(found).map((f) => f.id))
    const rule: Obj = { when: { field: first.id, exists: true }, value: 'Yes' }
    found.derived = { ...object(found.derived), [id]: { label, rules: [rule], otherwise: 'No' } }
  })
}

/** Where a field is used, in words, so that removing it breaks nothing. */
export function usesOf(view: Obj, dataset: string, field: string): string[] {
  const found: string[] = []
  const own = datasetOf(view, dataset)
  for (const [id, derived] of Object.entries(object(own?.derived))) {
    const rules = objects(object(derived).rules)
    if (id !== field && rules.some((r) => namesIn(r.when).includes(field))) {
      found.push(text(object(derived).label) || id)
    }
  }
  for (const section of allSections(view).filter((s) => s.dataset === dataset)) {
    const name = text(section.label) || text(section.id)
    const parts = [...objects(section.columns), ...objects(section.filters), object(section.defaultSort)]
    const widgets = objects(section.widgets)
    const inWidget = (w: Obj) =>
      ['groupBy', 'stackBy', 'rows', 'columns', 'dateField'].some((k) => w[k] === field) ||
      objects(w.columns).some((c) => c.field === field) ||
      object(w.sort).field === field ||
      Object.values(object(w.measure)).includes(field) ||
      namesIn(w.filter).includes(field)
    if (parts.some((p) => p.field === field) || section.groupBy === field || namesIn(section.filter).includes(field)) {
      found.push(name)
    }
    found.push(...widgets.filter(inWidget).map((w) => text(w.label)))
  }
  return [...new Set(found)]
}

export function removeCategory(view: Obj, dataset: string, field: string): Obj {
  return edit(view, (v) => {
    const found = datasetOf(v, dataset)
    if (!found) return
    const rest = { ...object(found.derived) }
    delete rest[field]
    found.derived = rest
  })
}

// Charts.

export const CHARTS: { type: string; label: string; fields: [string, string][] }[] = [
  { type: 'tile', label: 'Number', fields: [] },
  { type: 'bar', label: 'Bars', fields: [['groupBy', 'One bar for each']] },
  { type: 'donut', label: 'Ring', fields: [['groupBy', 'One part for each']] },
  {
    type: 'stacked-bar',
    label: 'Split bars',
    fields: [
      ['groupBy', 'One bar for each'],
      ['stackBy', 'Split by'],
    ],
  },
  {
    type: 'matrix',
    label: 'Grid of two fields',
    fields: [
      ['rows', 'Rows'],
      ['columns', 'Columns'],
    ],
  },
  { type: 'timeline', label: 'Over time', fields: [['dateField', 'Date']] },
]

const slots = (type: Json | undefined) => CHARTS.find((c) => c.type === type)?.fields.map(([name]) => name) ?? []
const isDate = (f: FieldInfo) => f.type === 'date' || f.type === 'datetime'

/** Fields that make sense for this part of a chart. */
export function chartFields(all: FieldInfo[], slot: string): FieldInfo[] {
  return slot === 'dateField' ? all.filter(isDate) : all
}

/** Another kind of chart, which keeps what the two have in common. */
export function setChart(widget: Obj, type: string, all: FieldInfo[]): Obj {
  const before = slots(widget.type).map((s) => text(widget[s]))
  const fresh: Obj = { ...widget, type }
  for (const slot of [...slots(widget.type), 'order', 'stackOrder', 'labels', 'stackLabels', 'bucket']) delete fresh[slot]
  if (type !== 'tile') delete fresh.ofTotal
  slots(type).forEach((slot, i) => {
    const fitting = chartFields(all, slot)
    const kept = fitting.find((f) => f.id === before[i]) ?? fitting.find((f) => !before.includes(f.id)) ?? fitting[0]
    if (kept) fresh[slot] = kept.id
  })
  return fresh
}

/** A page of charts about a list of records. `repeating` have few values. */
export function addCharts(view: Obj, dataset: string, repeating: string[]): Obj {
  return edit(view, (v) => {
    const found = datasetOf(v, dataset)
    if (!found) return
    withPages(v)
    const fields = fieldsOf(found)
    const label = text(found.label) || dataset
    const widgets: Obj[] = [{ type: 'tile', label }]
    for (const id of repeating.slice(0, 5)) {
      const field = fields.find((f) => f.id === id)
      if (field) widgets.push({ type: 'bar', label: field.label, groupBy: id })
    }
    const date = fields.find(isDate)
    if (date) widgets.push({ type: 'timeline', label: `${date.label} each month`, dateField: date.id, span: 2 })
    const section = {
      id: newId(`${dataset} charts`, sectionIds(v)),
      label: `${label} charts`,
      layout: 'dashboard',
      dataset,
      widgets,
    }
    const page = objects(v.pages).find((p) => p.id === 'overview')
    if (page) page.sections = [...sectionsOf(page), section]
    else v.pages = [{ id: 'overview', label: 'Overview', sections: [section] }, ...objects(v.pages)]
  })
}

// Which files a view is for, and what they must have, in plain words.

const lastName = (path: string) => {
  const steps = path.match(/"(?:[^"\\]|\\.)*"|[^/]+/g) ?? []
  const names = steps.filter((s) => s !== '*' && s !== '**')
  return (names.at(-1) ?? '').replace(/^@/, '').replaceAll(/^"|"$/g, '')
}

const wordsOf = (value: Json | undefined): string[] =>
  Array.isArray(value) ? value.filter((v) => typeof v === 'string') : typeof value === 'string' ? [value] : []

export function ruleWords(rule: Obj): string {
  const [name, given] = Object.entries(rule)[0] ?? ['', null]
  switch (name) {
    case 'rootKey':
      return `Has “${text(given)}” at the top`
    case 'rootElement':
      return `Its outer element is “${text(object(given).name)}”`
    case 'jsonSchemaId':
      return `Names its published structure as ${text(given)}`
    case 'csvHeaders':
      return `Has the columns ${wordsOf(object(given).includes ?? object(given).equals).join(', ')}`
    case 'exists':
      return `Has something at ${text(given)}`
    case 'equals':
      return `${lastName(text(object(given).path))} is “${wordsOf([object(given).value ?? '']).join('')}”`
    case 'fileGlob':
      return `Its name is like ${wordsOf(given).join(' or ')}`
    case 'documentTypes':
      return `It is in a folder for ${wordsOf(given).join(' or ')}`
    case 'structure':
      return `Has the structure of ${text(given).split('/').at(-1)?.replaceAll('-', ' ')}`
    case 'oscal':
      return `Is an OSCAL ${text(object(given).model).replaceAll('-', ' ')}`
    default:
      return name
  }
}

export function neededWords(needed: Json): string {
  const path = typeof needed === 'string' ? needed : text(object(needed).path)
  const kind = typeof needed === 'string' ? '' : text(object(needed).kind)
  const name = lastName(path)
  if (kind === 'array') return `A list called “${name}”`
  if (kind === 'object') return `A group called “${name}”`
  return path.includes('*') ? `“${name}” in the records` : `“${name}”`
}

/** Say where a mistake is with the names on screen. */
export function whereWords(view: Obj, at: string): string {
  let value: Json | undefined = view
  let name = ''
  for (const step of at.split('/').slice(1)) {
    const key = step.replaceAll('~1', '/').replaceAll('~0', '~')
    value = Array.isArray(value) ? value[Number(key)] : object(value)[key]
    if (isObject(value) && typeof value.label === 'string' && value.label) name = value.label
  }
  return name
}

/** The next version of a view that is saved again. */
export function nextVersion(version: string): string {
  const parts = /^(\d+)\.(\d+)\.(\d+)/.exec(version)
  return parts ? `${parts[1]}.${Number(parts[2]) + 1}.0` : '1.0.0'
}

// How values are written.

/** Formats a person can choose, with their words. */
export const FORMATS: [string, string][] = [
  ['text', 'Text'],
  ['number', 'Number'],
  ['date', 'Date'],
  ['datetime', 'Date and time'],
  ['boolean', 'Yes or no'],
  ['badge', 'Colored label'],
  ['percent', 'Percent'],
  ['url', 'Web address'],
  ['code', 'Code'],
  ['markdown', 'Long text'],
  ['list', 'List'],
  ['image', 'Picture'],
]

/** Types that count or join several values, whatever the format says. */
const FIXED = new Set(['count', 'distinct', 'family'])

const formatType = (format: string) => (['number', 'date', 'datetime', 'boolean'].includes(format) ? format : null)

/** The formats for a column. Some fields can be shown in one way only. */
export function columnFormats(dataset: Obj | null, field: string): [string, string][] {
  const known = fieldsOf(dataset).find((f) => f.id === field)
  if (!known || FIXED.has(known.type)) return []
  const usable = known.derived ? ['text', 'badge'] : FORMATS.map(([f]) => f).filter((f) => f !== 'list' && f !== 'image')
  return FORMATS.filter(([f]) => usable.includes(f))
}

/** Write a field of a table another way, in its column and its details. */
export function setFormat(view: Obj, section: string, field: string, format: string): Obj {
  return edit(view, (v) => {
    const table = find(v, section)?.section
    const dataset = datasetOf(v, table?.dataset)
    const column = objects(table?.columns).find((c) => c.field === field)
    if (!table || !dataset || !column) return
    if (format === 'text') delete column.format
    else column.format = format
    const read = object(dataset.fields)[field]
    if (!isObject(read)) return
    // The type decides how the field sorts. A label or a color changes neither.
    const type = formatType(format)
    if (type) read.type = type
    else if (format !== 'badge' && formatType(text(read.type))) delete read.type
    const detail = objects(object(table.detail).fields).find((f) => f.path !== undefined && f.path === read.path)
    if (detail) detail.format = format
  })
}

/** Give a field another name wherever this table shows it. */
export function renameField(view: Obj, section: string, field: string, label: string): Obj {
  return edit(view, (v) => {
    const table = find(v, section)?.section
    const dataset = datasetOf(v, table?.dataset)
    const read = object(dataset?.fields)[field] ?? object(dataset?.derived)[field]
    if (!table || !isObject(read)) return
    read.label = label
    for (const column of objects(table.columns)) if (column.field === field) delete column.label
    for (const shown of objects(object(table.detail).fields)) if (shown.path === read.path) shown.label = label
  })
}

/** Change the only entry with this id in a list inside a section. */
export function editSection(view: Obj, id: string, change: (section: Obj) => void): Obj {
  return edit(view, (v) => {
    const found = find(v, id)
    if (found) change(found.section)
  })
}

export function setIn(target: Obj, name: string, value: Json | undefined): void {
  const isEmpty = value === undefined || value === '' || (Array.isArray(value) && value.length === 0)
  if (isEmpty) delete target[name]
  else target[name] = value
}
