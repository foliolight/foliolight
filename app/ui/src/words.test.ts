// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { expect, test } from 'vitest'
import { count, day, failureText, fileSize } from './words'

test('sizes, counts and dates', () => {
  expect(fileSize(1)).toBe('1 byte')
  expect(fileSize(999)).toBe('999 bytes')
  expect(fileSize(1400)).toBe('1.4 KB')
  expect(fileSize(999_999)).toBe('1.0 MB')
  expect(fileSize(610_000_000)).toBe('610 MB')
  expect(count(1, 'item')).toBe('1 item')
  expect(count(0, 'item')).toBe('0 items')
  expect(day(null)).toBe('No date')
  expect(day(new Date(2026, 0, 5).getTime())).toBe('2026-01-05')
})

/** Every failure the service can give a person has its own sentence. */
test('failures have words', () => {
  const folder = join(import.meta.dirname, '../../../crates/foliolight-service/src')
  const code = readdirSync(folder)
    .filter((name) => name.endsWith('.rs'))
    .map((name) => readFileSync(join(folder, name), 'utf8'))
    .join('')
  const codes = [...code.matchAll(/(?:Failure|Self)::(?:new|with)\(\s*"([a-z-]+)"/g)].map((m) => m[1])
  // These only happen if the window itself makes a mistake.
  const internal = new Set(['bad-request', 'unknown-command', 'closed', 'no-library', 'internal'])
  const other = new Set(['still-opening', 'not-a-file', 'image-type-differs'])
  const unknown = failureText('?').what
  const missing = codes.filter(
    (c) => c && !internal.has(c) && !other.has(c) && failureText(c).what === unknown,
  )
  expect(codes.length).toBeGreaterThan(15)
  expect(missing).toEqual([])
})

/** Words the interface must not use. See section 12 of the design system. */
test('no forbidden words on screen', () => {
  const folder = import.meta.dirname
  const forbidden = /\b(schema|compliant|authentic|genuine|valid for submission)\b/i
  for (const name of readdirSync(folder)) {
    if (!/\.tsx?$/.test(name) || name.includes('.test.')) continue
    const text = readFileSync(join(folder, name), 'utf8')
      .replaceAll(/\/\*[\s\S]*?\*\/|\/\/.*/g, '')
      // The name of a key in view files, which is never shown.
      .replace("const VIEW_KEY = 'schema'", '')
    expect(forbidden.exec(text)?.[0], name).toBeUndefined()
  }
})
