// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { cpSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import type { Page } from '@playwright/test'
import { type App, expect, root, test } from './app'

const formats = join(root, 'fixtures/formats')
const expected = JSON.parse(
  readFileSync(join(root, 'fixtures/expected/format-vulnerability-detail-report.json'), 'utf8'),
) as Record<string, unknown>

/** A library with one folder for each published format. */
function packages(app: App, ...names: string[]): string {
  const folder = join(app.data, 'packages')
  for (const name of names) {
    mkdirSync(join(folder, 'Example', name), { recursive: true })
    cpSync(join(formats, name, 'valid.json'), join(folder, 'Example', name, 'valid.json'))
  }
  return folder
}

const count = async (page: Page) => {
  const text = await page.locator('.table-count').textContent()
  return Number(/^[\d,]+/.exec(text ?? '')?.[0].replace(',', ''))
}

test('a view is offered, used for the folder, and remembered', async ({ app, page }) => {
  await app.start({}, packages(app, 'vulnerability-detail-report'))
  await app.open('Example', 'vulnerability-detail-report', 'valid.json')
  await expect(page.getByRole('heading', { name: 'Matches: Vulnerability Detail Report' })).toBeVisible()
  await expect(page.getByRole('tab', { name: 'Document' })).toHaveCount(0)
  await app.checkAccessible()
  await page.getByRole('button', { name: 'Use this view for the folder' }).click()
  await expect(page.getByRole('tab', { name: 'Document' })).toHaveAttribute('aria-selected', 'true')
  await expect(page.getByRole('button', { name: /^Records/ })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Structure: no differences' })).toBeVisible()
  await app.checkAccessible()
  await page.reload()
  await app.open('Example', 'vulnerability-detail-report', 'valid.json')
  await expect(page.getByRole('button', { name: /^Records/ })).toBeVisible()
  // The button closes its menu as well.
  await page.getByRole('button', { name: 'View options' }).click()
  await expect(page.getByRole('menu')).toBeVisible()
  await page.getByRole('button', { name: 'View options' }).click()
  await expect(page.getByRole('menu')).toHaveCount(0)
  await page.getByRole('button', { name: 'View options' }).click()
  await app.checkAccessible()
  await page.getByRole('menuitem', { name: 'Stop using for this folder' }).click()
  // Saved once the menu offers the opposite.
  await expect(async () => {
    await page.getByRole('button', { name: 'View options' }).click()
    await expect(page.getByRole('menuitem', { name: 'Use for this folder' })).toBeVisible({ timeout: 500 })
  }).toPass()
  await page.reload()
  await app.open('Example', 'vulnerability-detail-report', 'valid.json')
  await expect(page.getByRole('heading', { name: /^Matches/ })).toBeVisible()
})

test('every number on the dashboard opens that many records', async ({ app, page }) => {
  // Opens some sixty numbers one by one: too long for the usual limit on a busy virtual machine.
  test.slow()
  expect(Object.keys(expected).length).toBeGreaterThan(0)
  await app.start({}, packages(app, 'vulnerability-detail-report'))
  await app.open('Example', 'vulnerability-detail-report', 'valid.json')
  await page.getByRole('button', { name: 'Just this file' }).click()
  const overview = page.getByRole('tab', { name: 'Overview' })
  const tiles = page.locator('.tile')
  await expect(tiles.first()).toBeVisible()
  const numbers = page.locator('.tile, .bars button, .columns button')
  const texts = await numbers.evaluateAll((all) =>
    all.map((e) => {
      const said = /([\d,]+) records?$/.exec(e.getAttribute('aria-label') ?? '')?.[1]
      const share = /([\d,]+)\D*$/
      const own = e.querySelector('.tile-share')
        ? null
        : e.querySelector('.tile-value, .bar-value, .column-value')?.firstChild?.textContent
      return said ?? own ?? e.querySelector('.tile-value')?.firstChild?.textContent ?? share.source
    }),
  )
  expect(texts.length).toBeGreaterThan(15)
  for (const [i, text] of texts.entries()) {
    await numbers.nth(i).click()
    await expect(page.getByRole('tab', { name: 'Vulnerabilities' })).toHaveAttribute('aria-selected', 'true')
    const wanted = Number(text.replace(',', ''))
    if (wanted === 0) await expect(page.getByText(/^No records match/)).toBeVisible()
    else await expect.poll(() => count(page), { message: `number ${i}` }).toBe(wanted)
    await overview.click()
    await expect(tiles.first()).toBeVisible()
  }
})

test('charts as tables, one or all, and the choice is kept', async ({ app, page }) => {
  await app.start({}, packages(app, 'vulnerability-detail-report'))
  await app.open('Example', 'vulnerability-detail-report', 'valid.json')
  await page.getByRole('button', { name: 'Just this file' }).click()
  await page.getByRole('button', { name: 'Show Overdue as a table' }).click()
  await expect(page.getByRole('table', { name: 'Overdue' })).toBeVisible()
  await page.getByRole('button', { name: 'Show all as tables' }).click()
  await expect(page.getByRole('table', { name: 'Current rating and exposure' })).toBeVisible()
  await expect(page.locator('.bars')).toHaveCount(0)
  await app.checkAccessible()
  await page.reload()
  await app.open('Example', 'vulnerability-detail-report', 'valid.json')
  await page.getByRole('button', { name: 'Just this file' }).click()
  await expect(page.getByRole('table', { name: 'Current rating and exposure' })).toBeVisible()
})

test('a table can be searched, filtered, sorted and read from the keyboard', async ({ app, page }) => {
  await app.start({}, packages(app, 'vulnerability-detail-report'))
  await app.open('Example', 'vulnerability-detail-report', 'valid.json')
  await page.getByRole('button', { name: 'Just this file' }).click()
  await page.getByRole('tab', { name: 'Overview' }).focus()
  await page.keyboard.press('ArrowRight')
  await expect(page.getByRole('tab', { name: 'Vulnerabilities' })).toBeFocused()
  await expect(page.locator('.table-count')).toHaveText(/^\d+ records$/)
  const all = await count(page)
  await page.getByRole('button', { name: 'Filters' }).click()
  const overdue = page.getByLabel('Overdue', { exact: true })
  const option = overdue.getByRole('option', { name: /^Yes \(/ })
  const wanted = Number(/\((\d+)\)/.exec((await option.textContent()) ?? '')?.[1])
  await overdue.selectOption({ label: `Yes (${wanted})` })
  await expect(page.locator('.table-count')).toHaveText(`${wanted} of ${all} records`)
  await app.checkAccessible()
  await page.getByRole('button', { name: 'Remove filter Overdue: Yes' }).click()
  await expect(page.locator('.table-count')).toHaveText(`${all} records`)
  const heading = page.getByRole('columnheader', { name: 'Tracking ID' })
  await heading.getByRole('button').click()
  await expect(heading).toHaveAttribute('aria-sort', 'ascending')
  const first = page.locator('.row-button').first()
  const lowest = await first.textContent()
  await heading.getByRole('button').click()
  await expect(heading).toHaveAttribute('aria-sort', 'descending')
  await expect(first).not.toHaveText(lowest ?? '')
  await page.getByRole('searchbox', { name: 'Search vulnerabilities' }).fill(lowest ?? '')
  await expect(page.locator('.table-count')).toHaveText(/^\d+ of/)
  await first.focus()
  await page.keyboard.press('Enter')
  const details = page.getByRole('complementary', { name: 'Details' })
  await expect(details.getByRole('heading', { name: lowest ?? '', exact: true })).toBeVisible()
  await app.checkAccessible()
  await details.getByRole('button', { name: 'Show in outline' }).click()
  await expect(page.locator('.path-bar code')).toHaveText(/^\/vulnerabilities\/\d+$/)
  await page.keyboard.press('Alt+1')
  // The search is still there.
  await expect(page.locator('.table-count')).toHaveText(/^\d+ of/)
})

test('text from a file is only ever text', async ({ app, page }) => {
  const folder = packages(app, 'vulnerability-detail-report')
  const file = join(folder, 'Example/vulnerability-detail-report/valid.json')
  const attack = '"><img src=x onerror=alert(1)><a href="javascript:alert(1)">x</a>'
  const report = JSON.parse(readFileSync(file, 'utf8')) as { vulnerabilities: Record<string, unknown>[] }
  for (const one of report.vulnerabilities) {
    one.providerTrackingId = attack
    one.finalDisposition = attack
    one.vulnerabilityDescription = attack
    one.potentialAgencyImpact = attack
  }
  writeFileSync(file, JSON.stringify(report))
  await app.start({}, folder)
  await app.open('Example', 'vulnerability-detail-report', 'valid.json')
  await page.getByRole('button', { name: /this view for the folder/ }).click()
  await expect(page.locator('.bar', { hasText: 'onerror' })).toBeVisible()
  await page.locator('.bar', { hasText: 'onerror' }).click()
  await page.locator('.row-button').first().click()
  await expect(page.getByRole('complementary', { name: 'Details' })).toContainText('onerror')
  await expect(page.locator('main img, main a, aside img, aside a')).toHaveCount(0)
})

test('a file that only looks like a format says how it differs', async ({ app, page }) => {
  const folder = packages(app, 'vulnerability-detail-report')
  const to = join(folder, 'Example/vulnerability-detail-report')
  cpSync(join(formats, 'vulnerability-detail-report/missing-field.json'), join(to, 'other.json'))
  await app.start({}, folder)
  await app.open('Example', 'vulnerability-detail-report', 'other.json')
  await expect(page.getByRole('heading', { name: 'Looks like: Vulnerability Detail Report' })).toBeVisible()
  await expect(page.getByText(/^Missing field/)).toBeVisible()
  await page.getByRole('button', { name: /^Structure: \d+ difference/ }).click()
  await app.checkAccessible()
  await page.getByRole('dialog').getByRole('button', { name: /^Line/ }).first().click()
  await expect(page.locator('.line.marked')).toBeVisible()
})

for (const name of [
  'accepted-vulnerability-info',
  'historical-ver-activity',
  'security-decision-record',
  'certification-package-overview',
  'incident-report',
  'significant-change-notifications',
  'ongoing-certification-report',
  'assessor-information',
  'advisor-information',
]) {
  test(`every page of the view for ${name}`, async ({ app, page }) => {
    await app.start({}, packages(app, name))
    await app.open('Example', name, 'valid.json')
    await page.getByRole('button', { name: 'Just this file' }).click()
    await expect(page.locator('.page')).toBeVisible()
    const pages = page.locator('.pages [role=tab]')
    for (let i = 0; i < Math.max(1, await pages.count()); i += 1) {
      if (await pages.count()) await pages.nth(i).click()
      await expect(page.getByText(/^Reading/)).toHaveCount(0)
      await expect(page.locator('.page')).not.toBeEmpty()
      await expect(page.getByRole('heading', { name: /^Cannot/ })).toHaveCount(0)
      await app.checkFit()
      await app.checkAccessible()
    }
  })
}

test('a Markdown file beside the documents is drawn as text, never as markup', async ({ app, page }) => {
  const folder = packages(app, 'vulnerability-detail-report')
  writeFileSync(
    join(folder, 'Example/vulnerability-detail-report/notes.md'),
    [
      '# Notes on this report',
      '',
      'Read **before** the review. <img src=x onerror="alert(1)">',
      '',
      '## Open points',
      '',
      '- [The plan](https://example.org/plan)',
      '- ![diagram](https://example.org/picture.png)',
      '',
      '| Item | Owner |',
      '| --- | --- |',
      '| Scan | A very long name that has to wrap inside the pane without pushing anything sideways at all |',
    ].join('\n'),
  )
  await app.start({}, folder)
  await app.row('Example').click()
  await app.row(/^vulnerability-detail-report/).click()
  await app.row(/notes\.md/).click()
  const text = page.getByRole('region', { name: 'Text of notes.md' })
  await expect(text.getByRole('heading', { level: 2, name: 'Notes on this report' })).toBeVisible()
  await expect(text.getByRole('heading', { level: 3, name: 'Open points' })).toBeVisible()
  await expect(text).toContainText('<img src=x onerror="alert(1)">')
  await expect(text).toContainText('[Picture: diagram]')
  await expect(text.locator('img, a')).toHaveCount(0)
  await expect(text.getByRole('button', { name: 'Copy link' })).toBeVisible()
  await app.checkAccessible()
  if (process.env.LOOK) await page.screenshot({ path: 'test-results/look/markdown.png' })
})
