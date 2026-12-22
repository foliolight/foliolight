// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { beforeEach, expect, test, vi } from 'vitest'
import type { Node, Step } from './types'

const { call } = vi.hoisted(() => ({ call: vi.fn() }))
vi.mock('./api', () => ({ call }))

const { Outline } = await import('./outline-model')

/** `{ list: [500 items of { id, name }], last: "end" }`, served in pages. */
const ITEMS = 500
let known = true

function node(id: number, step: string, kind: Node['kind'], children: number | null): Node {
  const preview = children === null && kind === 'text' ? `value of ${step}` : null
  return {
    id,
    line: id,
    step,
    name: Number.isNaN(Number(step)) ? step : null,
    kind,
    preview,
    shortened: false,
    children: known || preview ? children : null,
    attributes: [],
    hint: null,
  }
}

const list = () => node(1, 'list', 'list', ITEMS)
const item = (i: number) => node(1000 + i, String(i), 'object', 2)

function answer(command: string, args: { id: number; first: number; count: number; address: string }) {
  if (command === 'root') return node(0, '', 'object', 2)
  if (command === 'find') {
    const all: Record<string, Node> = { '': node(0, '', 'object', 2), '/list': list() }
    return [{ address: args.address, index: 0, node: all[args.address] ?? item(0) }]
  }
  let all: Node[] = [node(5000, 'id', 'text', null), node(5001, 'name', 'text', null)]
  if (args.id === 0) all = [list(), node(2, 'last', 'text', null)]
  if (args.id === 1) all = Array.from({ length: ITEMS }, (_, i) => item(i))
  return { items: all.slice(args.first, args.first + args.count), partial: false }
}

beforeEach(() => {
  known = true
  call.mockReset()
  call.mockImplementation(async (command, args) => answer(command, args))
})

const settle = () => new Promise((done) => setTimeout(done, 5))
const addresses = (outline: InstanceType<typeof Outline>, from: number, to: number) =>
  Array.from({ length: to - from }, (_, i) => outline.row(from + i).address)

test('opens, closes and counts rows', async () => {
  const outline = new Outline(1)
  await outline.start()
  expect(addresses(outline, 0, outline.rows)).toEqual(['/list', '/last'])
  await outline.expand('0')
  expect(outline.rows).toBe(2 + ITEMS)
  await outline.expand('0.1')
  expect(addresses(outline, 1, 7)).toEqual([
    '/list/0',
    '/list/1',
    '/list/1/id',
    '/list/1/name',
    '/list/2',
    '/list/3',
  ])
  expect(outline.row(outline.rows - 1).address).toBe('/last')
  for (const place of ['0', '0.1', '0.1.1', '0.7', '1']) {
    expect(outline.row(outline.rowOf(place)).place).toBe(place)
  }
  expect(outline.row(outline.parentRow(outline.rowOf('0.7'))).place).toBe('0')
  outline.collapse('0')
  expect(outline.rows).toBe(2)
})

test('loads only the pages that are looked at', async () => {
  const outline = new Outline(1)
  await outline.start()
  await outline.expand('0')
  const before = call.mock.calls.length
  expect(outline.row(1 + 450).node).toBeNull()
  outline.row(1 + 451)
  await settle()
  expect(call.mock.calls.length).toBe(before + 1)
  expect(outline.row(1 + 450).address).toBe('/list/450')
})

test('shows a place that was never loaded', async () => {
  const outline = new Outline(1)
  await outline.start()
  await outline.expand('0')
  await outline.expand('0.3')
  const way: Step[] = [
    { address: '', index: 0, node: node(0, '', 'object', 2) },
    { address: '/list', index: 0, node: list() },
    { address: '/list/420', index: 420, node: item(420) },
    { address: '/list/420/name', index: 1, node: node(5001, 'name', 'text', null) },
  ]
  const place = outline.reveal(way)
  expect(place).toBe('0.420.1')
  expect(outline.row(outline.rowOf(place)).address).toBe('/list/420/name')
})

test('unknown counts grow, then settle', async () => {
  known = false
  const outline = new Outline(1)
  await outline.start()
  await outline.expand('0')
  // 200 read so far, a row that loads more, then what follows the list.
  expect(outline.row(200).address).toBe('/list/199')
  expect(outline.row(201).node).toBeNull()
  await settle()
  expect(outline.row(400).address).toBe('/list/399')
  known = true
  await outline.recount()
  expect(outline.rows).toBe(2 + ITEMS)
})

test('a search result far ahead leaves no gap', async () => {
  known = false
  const outline = new Outline(1)
  await outline.start()
  await outline.expand('0')
  outline.reveal([
    { address: '', index: 0, node: node(0, '', 'object', 2) },
    { address: '/list', index: 0, node: list() },
    { address: '/list/420', index: 420, node: item(420) },
  ])
  expect(outline.row(outline.rowOf('0.420')).address).toBe('/list/420')
  // Row 201 was never read. It loads as itself, not as a later item.
  expect(outline.row(1 + 201).node).toBeNull()
  await settle()
  expect(outline.row(1 + 201).address).toBe('/list/201')
  expect(outline.row(outline.rowOf('0.420')).address).toBe('/list/420')
})

test('two values with one name are two rows', async () => {
  const twins = [node(10, 'same', 'object', 1), node(20, 'same', 'object', 1)]
  call.mockImplementation(async (command: string, args: { id: number }) => {
    if (command === 'root') return node(0, '', 'object', 2)
    if (args.id === 0) return { items: twins, partial: false }
    return { items: [node(args.id + 1, `inside ${args.id}`, 'text', null)], partial: false }
  })
  const outline = new Outline(1)
  await outline.start()
  await outline.expand('1')
  expect(addresses(outline, 0, outline.rows)).toEqual(['/same', '/same', '/same/inside 20'])
  expect(outline.rowOf('1')).toBe(1)
})
