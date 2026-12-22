// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { expect, test } from 'vitest'
import cases from './shown-cases.json'
import { valueText } from './values'

test.each(cases)('%s %s is shown as %s', (format, text, expected) => {
  expect(valueText(text ?? '', { format: format ?? '', labels: [['open', 'Open now']], badges: [] })).toBe(expected)
})
