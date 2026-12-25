// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { afterEach, expect, test, vi } from 'vitest'
import { dayOf } from './words'

afterEach(() => vi.unstubAllEnvs())

test('a time is shown as the day it was where the reader is', () => {
  vi.stubEnv('TZ', 'America/Los_Angeles')
  expect(dayOf('2026-10-15T02:00:00Z')).toBe('2026-10-14')
  vi.stubEnv('TZ', 'Asia/Tokyo')
  expect(dayOf('2026-10-14T23:00:00Z')).toBe('2026-10-15')
})

test('a time that cannot be read is shown as written', () => {
  expect(dayOf('2026-10-14 or so')).toBe('2026-10-14')
})
