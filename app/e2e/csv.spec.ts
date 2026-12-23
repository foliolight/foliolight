// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { cpSync, mkdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { type App, expect, root, test } from './app'

const SAMPLE = 'fixtures/library/Cobalt Example Systems/VulnReports/vuln-report-2026-09.csv'

async function start(app: App, sample: string) {
  const folder = join(app.data, 'packages')
  mkdirSync(join(folder, 'Example', 'Lists'), { recursive: true })
  cpSync(join(root, sample), join(folder, 'Example', 'Lists', 'list.csv'))
  await app.start({}, folder)
  await app.open('Example', 'Lists', 'list.csv')
}

test('a CSV file opens as a table without a view', async ({ app, page }) => {
  await start(app, SAMPLE)
  const heading = readFileSync(join(root, SAMPLE), 'utf8').split(/\r?\n/)[0]?.split(',') ?? []
  await expect(page.locator('.data-table thead button')).toHaveText(heading)
  await expect(page.locator('.notices .notice')).toHaveCount(0)
  await expect(page.getByRole('combobox', { name: 'View' })).toHaveValue('plain:csv')
  // Nothing to save for a folder: it is what every CSV file gets.
  await expect(page.getByRole('button', { name: 'Use this view for the folder' })).toHaveCount(0)
  await app.checkAccessible()
  const count = page.locator('.table-count')
  await expect(count).toHaveText(/^\d/)
  const all = await count.textContent()
  await page.getByRole('button', { name: 'Chart', exact: true }).click()
  await page.getByLabel('Chart this column').selectOption('Disposition')
  await page.getByRole('group', { name: 'Records by Disposition' }).getByRole('button', { name: /fixed/ }).click()
  await expect(count).not.toHaveText(all ?? '')
  // It can be put away, and a view can be started from it.
  await page.getByRole('combobox', { name: 'View' }).selectOption('None')
  await expect(page.getByRole('tab', { name: 'Outline' })).toHaveAttribute('aria-selected', 'true')
  await page.getByRole('combobox', { name: 'View' }).selectOption('Plain table')
  await expect(page.locator('.data-table')).toBeVisible()
  await page.getByRole('button', { name: 'Build a view' }).first().click()
  await expect(page.getByRole('heading', { name: 'Step 1 of 5: Sample' })).toBeVisible()
})

test('formulas in a CSV file are only text', async ({ app, page }) => {
  await start(app, 'fixtures/malicious/csv-formula-injection.csv')
  await expect(page.locator('.data-table tbody')).toContainText('=')
  await app.checkAccessible()
})

test('a damaged CSV file says so', async ({ app, page }) => {
  await start(app, 'fixtures/malicious/csv-malformed-quotes-delims-nul.csv')
  await expect(page.getByRole('heading', { name: 'Cannot read this file' })).toBeVisible()
  await expect(page.locator('.data-table')).toHaveCount(0)
})
