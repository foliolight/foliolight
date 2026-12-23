// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import type { Page } from '@playwright/test'
import { type App, expect, test } from './app'

/** A view of the user's own, since no built-in view has a donut. */
const view = {
  apiVersion: 'foliolight/view-schema/v1',
  kind: 'ViewSchema',
  metadata: { id: 'user/marks', name: 'Chart marks', version: '1.0.0' },
  match: { formats: ['json'], all: [{ rootKey: 'chartMarks' }] },
  datasets: [
    {
      id: 'items',
      label: 'Items',
      source: '/chartMarks/*',
      fields: { kind: { path: 'kind', label: 'Kind' }, grade: { path: 'grade', label: 'Grade', type: 'number' } },
    },
  ],
  pages: [
    {
      id: 'overview',
      label: 'Overview',
      sections: [
        {
          id: 'charts',
          label: 'Items',
          layout: 'dashboard',
          dataset: 'items',
          widgets: [
            { type: 'donut', label: 'Kinds', groupBy: 'kind' },
            { type: 'donut', label: 'Grades', groupBy: 'grade' },
            { type: 'stacked-bar', label: 'Grades by kind', groupBy: 'grade', stackBy: 'kind', span: 2 },
          ],
        },
      ],
    },
  ],
}

/** Eight kinds, nine of the first down to two of the last, and one without. */
function items() {
  const grades = [1, 2, undefined, 'high']
  const rows = [...'abcdefgh'].flatMap((letter, i) =>
    Array.from({ length: 9 - i }, (_, n) => ({ kind: `Kind ${letter.toUpperCase()}`, grade: grades[n % 4] })),
  )
  return [...rows, { grade: 1 }]
}

async function show(app: App, page: Page, settings: object = {}) {
  mkdirSync(join(app.data, 'views'), { recursive: true })
  writeFileSync(join(app.data, 'views/marks.view.json'), JSON.stringify(view))
  const folder = join(app.data, 'packages')
  mkdirSync(join(folder, 'Example/Marks'), { recursive: true })
  writeFileSync(join(folder, 'Example/Marks/marks.json'), JSON.stringify({ chartMarks: items() }))
  await app.start(settings, folder).catch(() => undefined)
  const tree = page.getByRole('tree', { name: 'Systems and files' })
  if (!(await tree.isVisible())) await page.getByRole('button', { name: 'Library', exact: true }).click()
  for (const name of ['Example', 'Marks', 'marks.json']) await app.row(name).first().click()
  await page.getByRole('button', { name: 'Just this file' }).click()
  await expect(page.getByRole('group', { name: 'Kinds', exact: true })).toBeVisible()
}

/** The mark of each entry, with its name. */
const legend = (page: Page, card: string) =>
  page
    .getByRole('group', { name: card, exact: true })
    .locator('.donut-legend li, .legend li')
    .evaluateAll((all) =>
      all.map((li) => ({
        mark: /fill-([\w-]+)/.exec(li.querySelector('.swatch')?.className ?? '')?.[1],
        name: li.querySelector('.bar-name')?.textContent ?? li.textContent,
      })),
    )

test('every part of a chart has its own mark, and what is missing stays counted', async ({ app, page }) => {
  await show(app, page)

  // Four kinds, the rest together, and the record without one kept apart.
  expect(await legend(page, 'Kinds')).toEqual([
    { mark: '1', name: 'Kind A' },
    { mark: '2', name: 'Kind B' },
    { mark: '3', name: 'Kind C' },
    { mark: '4', name: 'Kind D' },
    { mark: 'other', name: '4 other values' },
    { mark: 'none', name: 'Not stated' },
  ])
  const grades = await legend(page, 'Grades')
  expect(grades.map((g) => g.mark)).toEqual(['1', '2', 'unreadable', 'none'])
  const stacked = await legend(page, 'Grades by kind')
  expect(new Set(stacked.map((s) => s.mark)).size).toBe(stacked.length)

  // A slice is told apart by its pattern too, as in the legend.
  const slices = await page
    .getByRole('group', { name: 'Kinds', exact: true })
    .locator('svg g circle:not(.slice-edge)')
    .evaluateAll((all) =>
      all.map((c) => {
        const id = /url\(#(.+)\)/.exec(c.getAttribute('stroke') ?? '')?.[1]
        return { mark: c.getAttribute('class')?.slice(6), pattern: id ? !!document.getElementById(id) : null }
      }),
    )
  expect(slices).toEqual([
    { mark: '1', pattern: null },
    { mark: '2', pattern: true },
    { mark: '3', pattern: true },
    { mark: '4', pattern: true },
    { mark: 'other', pattern: true },
    { mark: 'none', pattern: null },
  ])
  await app.checkFit()
  await app.checkAccessible()

  // The rest together are the four smallest kinds: 5, 4, 3 and 2 records.
  await page.getByRole('button', { name: /^4 other values/ }).click()
  await expect(page.locator('.table-count')).toHaveText(`14 of ${items().length} records`)
})

test.describe('pictures of chart marks', () => {
  test.skip(!process.env.LOOK, 'set LOOK to take screenshots')
  for (const theme of ['light', 'dark']) {
    for (const [width, height, scale] of [
      [960, 640, 100],
      [960, 640, 160],
      [1440, 900, 100],
      [1440, 900, 160],
    ] as const) {
      test(`${theme} ${width} ${scale}`, async ({ app, page }) => {
        await page.setViewportSize({ width, height })
        await show(app, page, { 'ui.theme': theme, 'ui.textScale': scale })
        const name = `test-results/look/marks-${theme}-${width}-${scale}`
        await page.screenshot({ path: `${name}.png` })
        await page.getByRole('group', { name: 'Grades by kind', exact: true }).scrollIntoViewIfNeeded()
        await page.screenshot({ path: `${name}-2.png` })
        await app.checkFit()
      })
    }
  }
})
