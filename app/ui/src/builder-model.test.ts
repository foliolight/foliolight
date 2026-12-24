// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { expect, test } from 'vitest'
import {
  addCategory,
  addCharts,
  addPage,
  allSections,
  datasetOf,
  fieldsOf,
  find,
  fromTests,
  linkable,
  linksOf,
  moveSection,
  moveToPage,
  neededWords,
  notesFor,
  newId,
  nextVersion,
  object,
  objects,
  placeOf,
  removeCategory,
  removePage,
  removeSection,
  renameField,
  restoreSection,
  ruleWords,
  setChart,
  setFormat,
  setLayout,
  setLink,
  setPlace,
  simpleTests,
  usesOf,
  whereWords,
  type FieldFound,
  type Obj,
} from './builder-model'

const field = (path: string, more: Obj = {}): FieldFound => ({
  path,
  label: path,
  field: { path, label: path, ...more },
  shown: { path, label: path },
  records: 2,
  of: 2,
})

const FOUND = [field('id'), field('state'), field('due', { type: 'date' }), field('note')]

const ofCsv = (name: string, path: string): FieldFound => ({
  ...field(name),
  field: { column: name, label: name },
  shown: { path, label: name },
})

const start = (): Obj => ({
  sections: [
    { id: 'about', label: 'About', source: '/', layout: 'fields', fields: [{ path: 'title' }] },
    {
      id: 'items',
      label: 'Items',
      layout: 'table',
      dataset: 'items',
      columns: [{ field: 'id' }, { field: 'state' }],
      filters: [{ field: 'state' }],
      detail: { fields: [{ path: 'id' }, { path: 'state' }] },
    },
    { id: 'end', label: 'End', source: '/end', layout: 'tree' },
  ],
  datasets: [
    {
      id: 'items',
      label: 'Items',
      source: '/items/*',
      fields: { id: { path: 'id' }, state: { path: 'state' }, due: { path: 'due', type: 'date' } },
    },
  ],
})

const ids = (view: Obj) => allSections(view).map((s) => s.id)
const table = (view: Obj) => find(view, 'items')?.section ?? {}

test('parts leave, come back to their place, and move', () => {
  const view = start()
  const without = removeSection(view, 'items')
  expect(ids(without)).toEqual(['about', 'end'])
  expect(ids(view)).toEqual(['about', 'items', 'end'])
  expect(restoreSection(without, view, 'items')).toEqual(view)
  expect(ids(restoreSection(removeSection(without, 'about'), view, 'about'))).toEqual(['about', 'end'])
  expect(ids(moveSection(view, 'end', -1))).toEqual(['about', 'end', 'items'])
  expect(moveSection(view, 'about', -1)).toEqual(view)
  const paged = addPage(view, 'More')
  expect(objects(paged.pages).map((p) => p.id)).toEqual(['contents', 'more'])
  expect(paged.sections).toBeUndefined()
  const across = moveToPage(paged, 'about', 'more')
  expect(find(across, 'about')?.page.id).toBe('more')
  // A part that comes back does so on its own page.
  expect(find(restoreSection(removeSection(across, 'about'), paged, 'about'), 'about')?.page.id).toBe('contents')
})

test('a field is a column, in the details, or hidden', () => {
  let view = start()
  const [, state, due, note] = FOUND as [FieldFound, FieldFound, FieldFound, FieldFound]
  expect(FOUND.map((f) => placeOf(view, table(view), f))).toEqual(['column', 'column', 'hidden', 'hidden'])
  view = setPlace(view, 'items', FOUND, note, 'column')
  expect(object(datasetOf(view, 'items')?.fields).note).toEqual(note.field)
  expect(placeOf(view, table(view), note)).toBe('column')
  // The same choice again changes nothing.
  expect(setPlace(view, 'items', FOUND, note, 'column')).toEqual(view)
  view = setPlace(view, 'items', FOUND, state, 'details')
  expect(placeOf(view, table(view), state)).toBe('details')
  // A filter needs its column.
  expect(table(view).filters).toBeUndefined()
  view = setPlace(view, 'items', FOUND, due, 'hidden')
  expect(view.hidden).toEqual(['/items/*/due'])
  view = setPlace(view, 'items', FOUND, due, 'details')
  expect(view.hidden).toBeUndefined()
})

test('a table without a list of details keeps what it showed', () => {
  const view = start()
  delete table(view).detail
  const changed = setPlace(view, 'items', FOUND, FOUND[1] as FieldFound, 'details')
  const shown = objects(object(table(changed).detail).fields).map((f) => f.path)
  expect(shown).toEqual(['id', 'state'])
})

test('a list can be shown as cards', () => {
  const view = setLayout(start(), 'items', 'cards')
  expect(table(view)).toEqual({
    id: 'items',
    label: 'Items',
    source: '/items/*',
    layout: 'cards',
    fields: [{ path: 'id' }, { path: 'state' }],
  })
})

test('tests go to a condition and back', () => {
  const tests = [
    { field: 'state', test: 'equals', value: 'open' },
    { field: 'due', test: 'before', value: 'today' },
    { field: 'score', test: 'after', value: '7' },
    { field: 'note', test: 'missing', value: '' },
  ]
  expect(fromTests(tests)).toEqual({
    all: [
      { field: 'state', equals: 'open' },
      { field: 'due', before: 'today' },
      { field: 'score', after: 7 },
      { field: 'note', missing: true },
    ],
  })
  expect(simpleTests(fromTests(tests))).toEqual(tests)
  expect(simpleTests({ field: 'open', equals: true })).toEqual([{ field: 'open', test: 'equals', value: 'true' }])
  // What the editor cannot show is not touched.
  expect(simpleTests({ any: [{ field: 'a', equals: '1' }] })).toBeNull()
  expect(simpleTests({ field: 'a', in: ['1', '2'] })).toBeNull()
  expect(simpleTests({ all: [{ not: { field: 'a', equals: '1' } }] })).toBeNull()
})

test('categories and charts know what they use', () => {
  let view = addCategory(start(), 'items', 'Is late')
  expect(fieldsOf(datasetOf(view, 'items')).at(-1)).toEqual({ id: 'is-late', label: 'Is late', type: 'text', derived: true })
  expect(usesOf(view, 'items', 'id')).toEqual(['Is late', 'Items'])
  view = addCharts(view, 'items', ['is-late', 'state'])
  const page = objects(view.pages)[0] ?? {}
  expect(page.label).toBe('Overview')
  const widgets = objects(objects(page.sections)[0]?.widgets)
  expect(widgets.map((w) => w.type)).toEqual(['tile', 'bar', 'bar', 'timeline'])
  expect(usesOf(view, 'items', 'is-late')).toEqual(['Is late'])
  expect(usesOf(view, 'items', 'due')).toEqual(['due each month'])
})

test('another kind of chart keeps what fits', () => {
  const all = fieldsOf(datasetOf(start(), 'items'))
  const bar = { type: 'bar', label: 'State', groupBy: 'state', order: ['open'] }
  expect(setChart(bar, 'stacked-bar', all)).toEqual({ type: 'stacked-bar', label: 'State', groupBy: 'state', stackBy: 'id' })
  expect(setChart(bar, 'timeline', all)).toEqual({ type: 'timeline', label: 'State', dateField: 'due' })
  expect(setChart(bar, 'tile', all)).toEqual({ type: 'tile', label: 'State' })
})

test('names and formats change everywhere they show', () => {
  let view = renameField(start(), 'items', 'state', 'Status')
  expect(object(object(datasetOf(view, 'items')?.fields).state).label).toBe('Status')
  expect(objects(object(table(view).detail).fields)[1]?.label).toBe('Status')
  view = setFormat(view, 'items', 'state', 'date')
  expect(object(object(datasetOf(view, 'items')?.fields).state).type).toBe('date')
  view = setFormat(view, 'items', 'state', 'text')
  expect(object(object(datasetOf(view, 'items')?.fields).state).type).toBeUndefined()
})

test('rules in plain words', () => {
  expect(ruleWords({ rootKey: 'findings' })).toBe('Has “findings” at the top')
  expect(ruleWords({ csvHeaders: { includes: ['A', 'B'] } })).toBe('Has the columns A, B')
  expect(neededWords({ path: '/findings', kind: 'array' })).toBe('A list called “findings”')
  expect(neededWords('/findings/*/host/"a/b"')).toBe('“a/b” in the records')
  expect(whereWords(start(), '/sections/1/columns/0/field')).toBe('Items')
  expect(newId('Séance 1/2', ['s-ance-1-2'])).toBe('s-ance-1-2-2')
  expect(nextVersion('1.2.3')).toBe('1.3.0')
})

test('a part inside another comes back inside it', () => {
  const view = start()
  objects(view.sections)[2]!.sections = [
    { id: 'inner', label: 'Inner', source: '/x', layout: 'tree', sections: [{ id: 'deep', label: 'Deep' }] },
  ]
  const without = removeSection(view, 'inner')
  expect(ids(without)).toEqual(['about', 'items', 'end'])
  expect(restoreSection(without, view, 'inner')).toEqual(view)
  // What moved out of it at any depth is not there twice.
  const moved = structuredClone(without)
  const top = moved.sections as Obj[]
  top.push({ id: 'deep', label: 'Deep' })
  expect(ids(restoreSection(moved, view, 'inner')).filter((i) => i === 'deep')).toHaveLength(1)
})

test('another layout keeps what is not about the layout', () => {
  const view = start()
  Object.assign(table(view), { collapsed: true, emptyText: 'None.', 'x-note': 'mine' })
  const cards = table(setLayout(view, 'items', 'cards'))
  expect(cards).toMatchObject({ collapsed: true, emptyText: 'None.', 'x-note': 'mine' })
  expect(cards.columns).toBeUndefined()
})

test('columns of a CSV file have a path with quotes', () => {
  const view: Obj = {
    sections: [
      {
        id: 'items',
        layout: 'table',
        dataset: 'items',
        columns: [{ field: 'a' }, { field: 'b', label: 'Bee', format: 'badge', enumLabels: { x: 'X' } }],
      },
    ],
    datasets: [{ id: 'items', source: '/rows/*', fields: { a: { column: 'A "q"' }, b: { column: 'B' } } }],
  }
  const all = [ofCsv('A "q"', '"A \\"q\\""'), ofCsv('B', '"B"')]
  expect(objects(table(setLayout(view, 'items', 'cards')).fields)[0]?.path).toBe('"A \\"q\\""')
  let changed = setPlace(view, 'items', all, all[0] as FieldFound, 'details')
  const details = () => objects(object(table(changed).detail).fields)
  // The names and colors of a column are kept in the details.
  expect(details()[1]).toEqual({ path: '"B"', label: 'Bee', format: 'badge', enumLabels: { x: 'X' } })
  changed = renameField(changed, 'items', 'b', 'Other')
  changed = setFormat(changed, 'items', 'b', 'number')
  expect(details()[1]).toMatchObject({ label: 'Other', format: 'number' })
})

test('a page and a category leave', () => {
  const paged = addPage(start(), 'More')
  const gone = removePage(paged, 'more')
  expect(ids(gone)).toEqual(ids(start()))
  const view = addCategory(start(), 'items', 'Urgent')
  const [name] = Object.keys(object(datasetOf(view, 'items')?.derived))
  expect(name).toBeDefined()
  expect(object(datasetOf(removeCategory(view, 'items', name as string), 'items')?.derived)).toEqual({})
})

test('notes stay only beside the part they are about', () => {
  const view = start()
  const notes = { '/sections/1': 'A table.', '/sections/2': 'Deep.' }
  const draft = { view, notes } as unknown as Parameters<typeof notesFor>[0]
  expect(notesFor(draft, view)).toEqual(notes)
  expect(notesFor(draft, removeSection(view, 'items'))).toEqual({})
  expect(notesFor(draft, removeSection(view, 'end'))).toEqual({ '/sections/1': 'A table.' })
})

test('links to other files come and go', () => {
  const view: Obj = { ...start(), links: { remoteUrls: 'copy-only' } }
  expect(linkable(view).map(([path]) => path)).toEqual(['title', 'id', 'state'])
  const link: Obj = { id: 'link', field: 'id', target: { documentType: 'SSP', idKind: 'oscal-control-id' } }
  const one = setLink(view, 0, link)
  expect(linksOf(one)).toEqual([link])
  expect(linksOf(setLink(one, 0, { ...link, field: 'state' }))[0]?.field).toBe('state')
  expect(setLink(one, 0, null)).toEqual(view)
  expect(setLink(setLink(start(), 0, link), 0, null)).toEqual(start())
})

test('columns can lead to another file when a table names no details', () => {
  const view: Obj = {
    datasets: [{ id: 'items', source: '/items/*', fields: { state: { path: 'state' } } }],
    sections: [
      {
        id: 'items',
        layout: 'table',
        dataset: 'items',
        columns: [
          { path: 'id', label: 'ID' },
          { field: 'state', label: 'State' },
        ],
      },
    ],
  }
  expect(linkable(view)).toEqual([
    ['id', 'ID'],
    ['state', 'State'],
  ])
})
