// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { expect, test } from 'vitest'
import { highlight } from './highlight'

const kinds = (line: string, format: 'JSON' | 'XML' | 'YAML' | 'CSV') =>
  highlight(line, format)
    .filter((p) => p.kind !== null && p.kind !== 'mark')
    .map((p) => [p.kind, p.text])

test('never changes the text', () => {
  const lines = [
    '  "a \\" b": [1.5e3, true, null, "x"],',
    '"cut off in the mid',
    '<a b="1" c=\'<img onerror=x>\'>text &amp; more</a><!-- note -->',
    '- key: "value" # note',
    'a,"b, c",d',
    '\u202e{}[]<<>>""\'\'::',
  ]
  for (const line of lines) {
    for (const format of ['JSON', 'XML', 'YAML', 'CSV'] as const) {
      expect(highlight(line, format).map((p) => p.text).join('')).toBe(line)
    }
  }
})

test('colors by kind', () => {
  expect(kinds('"a": ["b", 1, true]', 'JSON')).toEqual([
    ['key', '"a"'],
    ['string', '"b"'],
    ['number', '1'],
    ['word', 'true'],
  ])
  expect(kinds('<a b="1">', 'XML')).toEqual([
    ['key', 'a'],
    ['word', 'b'],
    ['string', '"1"'],
  ])
  expect(kinds('key: "v"', 'YAML')).toEqual([
    ['key', 'key'],
    ['string', '"v"'],
  ])
})

test('a very long line is quick', () => {
  const started = performance.now()
  for (const text of ['"'.repeat(2000), '<'.repeat(2000), 'a:'.repeat(1000), "'".repeat(2000)]) {
    for (const format of ['JSON', 'XML', 'YAML'] as const) highlight(text, format)
  }
  expect(performance.now() - started).toBeLessThan(500)
})
