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
  moveSection,
  moveToPage,
  neededWords,
  newId,
  nextVersion,
  object,
  objects,
  placeOf,
  removeSection,
  renameField,
  restoreSection,
  ruleWords,
  setChart,
  setFormat,
  setLayout,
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
