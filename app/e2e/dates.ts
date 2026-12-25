// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { readFileSync, utimesSync } from 'node:fs'
import { join, resolve } from 'node:path'

/** Git does not keep file dates, and some version ordering depends on them. */
export default function setFixtureDates() {
  const fixtures = resolve(import.meta.dirname, '../../fixtures')
  const text = readFileSync(join(fixtures, 'library-mtimes.json'), 'utf8')
  const { files } = JSON.parse(text) as { files: Record<string, { unix: number }> }
  for (const [path, { unix }] of Object.entries(files)) {
    utimesSync(join(fixtures, 'library', path), unix, unix)
  }
}
