// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { cpSync, existsSync, mkdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { type App, expect, root, test } from './app'

const NAME = 'vulnerability-detail-report'

async function start(app: App): Promise<string> {
  const folder = join(app.data, 'packages')
  mkdirSync(join(folder, 'Example', NAME), { recursive: true })
  cpSync(join(root, 'fixtures/formats', NAME, 'valid.json'), join(folder, 'Example', NAME, 'valid.json'))
  await app.start({}, folder)
  await app.open('Example', NAME, 'valid.json')
  await app.page.getByRole('button', { name: 'Just this file' }).click()
  await expect(app.page.locator('.tile').first()).toBeVisible()
  return folder
}

const lines = (path: string) => readFileSync(path, 'utf8').replace(/\r\n$/, '').split('\r\n')

test('a filtered table is saved as it is on screen', async ({ app, page }) => {
  await start(app)
  await page.locator('.tile').nth(1).click()
  await expect(page.locator('.table-count')).toHaveText(/^\d+ of \d+/)
  const shown = Number(/^\d+/.exec((await page.locator('.table-count').textContent()) ?? '')?.[0])
  await page.keyboard.press('Control+Shift+E')
  const dialog = page.getByRole('dialog', { name: 'Export' })
  await expect(dialog).toBeVisible()
  await app.checkAccessible()
  await dialog.getByRole('radio', { name: 'CSV (.csv)' }).check()
  // The first time the person closes the save dialog without choosing.
  await dialog.getByRole('button', { name: 'Choose where to save...' }).click()
  await expect(dialog.getByRole('button', { name: 'Choose where to save...' })).toBeEnabled()
  const to = join(app.data, 'list.csv')
  await app.host({ save: to })
  await dialog.getByRole('button', { name: 'Choose where to save...' }).click()
  await expect(dialog.getByText(`Saved ${shown} rows.`)).toBeVisible()
  await app.checkAccessible()
  const headings = await page.locator('.data-table thead button').allTextContents()
  expect(lines(to)[0]).toBe(`\ufeff${headings.join(',')}`)
  const about = readFileSync(join(app.data, 'list.about.txt'), 'utf8')
  const chip = await page.locator('.chip span').first().textContent()
  expect(about).toContain(`Filters: ${chip}`)
  await dialog.getByRole('button', { name: 'Show in folder' }).click()
  await expect.poll(async () => (await app.host()).opened.at(-1)).toContain('list.csv')
  expect((await app.host()).askedToSave[0]).toMatch(/^valid - .*Vulnerabilities - .*\.csv$/)
  await dialog.getByRole('button', { name: 'Done' }).click()
  await expect(dialog).toHaveCount(0)
})

test('the numbers of every chart can be saved', async ({ app, page }) => {
  await start(app)
  const buttons = page.locator('.card .export')
  const charts = await buttons.count()
  expect(charts).toBeGreaterThan(4)
  for (let i = 0; i < charts; i += 1) {
    const to = join(app.data, `chart-${i}.csv`)
    await app.host({ save: to })
    await buttons.nth(i).click()
    const dialog = page.getByRole('dialog', { name: 'Export chart data' })
    await dialog.getByRole('radio', { name: 'CSV (.csv)' }).check()
    await dialog.getByRole('button', { name: 'Choose where to save...' }).click()
    await expect(dialog.getByText(/^Saved \d+ rows?\.$/)).toBeVisible()
    expect(lines(to).length).toBeGreaterThan(1)
    await dialog.getByRole('button', { name: 'Done' }).click()
  }
})

test('saving among package files asks first and replaces nothing', async ({ app, page }) => {
  const folder = await start(app)
  const inside = join(folder, 'Example', NAME, 'list.xlsx')
  await page.getByRole('tab', { name: 'Vulnerabilities' }).click()
  await app.host({ save: inside })
  await page.getByRole('button', { name: 'Export...' }).click()
  const dialog = page.getByRole('dialog', { name: 'Export' })
  await dialog.getByRole('button', { name: 'Choose where to save...' }).click()
  await expect(dialog.getByText('This folder is part of your package library.')).toBeVisible()
  expect(existsSync(inside)).toBe(false)
  await app.checkAccessible()
  await dialog.getByRole('button', { name: 'Save here anyway' }).click()
  await expect(dialog.getByText(/^Saved/)).toBeVisible()
  expect(readFileSync(inside).subarray(0, 2).toString()).toBe('PK')
  await dialog.getByRole('button', { name: 'Done' }).click()
  await page.getByRole('button', { name: 'Export...' }).click()
  await dialog.getByRole('button', { name: 'Choose where to save...' }).click()
  await expect(dialog.getByRole('heading', { name: 'Nothing was saved' })).toBeVisible()
  await app.checkAccessible()
})

test('no export buttons when it is turned off', async ({ app, page }) => {
  await start(app)
  await expect(page.locator('.export').first()).toBeVisible()
  await app.call('changeSettings', { 'export.enabled': false })
  await page.reload()
  await app.open('Example', NAME, 'valid.json')
  await page.getByRole('button', { name: 'Just this file' }).click()
  await expect(page.locator('.tile').first()).toBeVisible()
  await expect(page.locator('.export')).toHaveCount(0)
})

test('any column of a table can be charted without changing the view', async ({ app, page }) => {
  await start(app)
  await page.locator('.tile').first().click()
  const count = page.locator('.table-count')
  await expect(count).toHaveText(/^\d+ records$/)
  const all = Number(/^\d+/.exec((await count.textContent()) ?? '')?.[0])
  const button = page.getByRole('button', { name: 'Chart', exact: true })
  await button.click()
  await expect(button).toHaveAttribute('aria-expanded', 'true')
  await page.getByLabel('Chart this column').selectOption('Detection source')
  const chart = page.getByRole('group', { name: 'Records by Detection source' })
  const bars = chart.locator('.bar')
  await expect(bars.first()).toBeVisible()
  await app.checkAccessible()
  const sizes = async () => (await chart.locator('.bar-value').allTextContents()).map((t) => parseInt(t, 10))
  expect((await sizes()).reduce((a, b) => a + b, 0)).toBe(all)

  // One bar narrows the table to its records, and the other bars stay.
  const before = await sizes()
  await bars.first().click()
  await expect(count).toHaveText(`${before[0]} of ${all} records`)
  expect(await sizes()).toEqual(before)
  await page.locator('.chip button').last().click()
  await expect(count).toHaveText(`${all} records`)

  // A search narrows both.
  await page.getByRole('searchbox', { name: 'Search vulnerabilities' }).fill('EX-VDR-001')
  await expect(count).toHaveText(/ of /)
  const found = Number(/^\d+/.exec((await count.textContent()) ?? '')?.[0])
  await expect.poll(async () => (await sizes()).reduce((a, b) => a + b, 0)).toBe(found)

  const to = join(app.data, 'chart.csv')
  await app.host({ save: to })
  await chart.locator('.export').click()
  const dialog = page.getByRole('dialog', { name: 'Export' })
  await dialog.getByRole('radio', { name: 'CSV (.csv)' }).check()
  await dialog.getByRole('button', { name: 'Choose where to save...' }).click()
  await expect(dialog.getByText(/^Saved/)).toBeVisible()
  expect(lines(to)[0]).toBe('\ufeffDetection source,Records,Share')
  expect(readFileSync(join(app.data, 'chart.about.txt'), 'utf8')).toContain('contains "EX-VDR-001"')
})
