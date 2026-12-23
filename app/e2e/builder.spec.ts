// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import type { Page } from '@playwright/test'
import { expect, test, type App } from './app'

const severities = ['high', 'low', 'medium', 'low', 'low', 'high', 'medium', 'low']

const sample = (more: object = {}) => ({
  export: {
    title: 'Example scan',
    generated: '2026-10-01',
    source: 'Example Scanner',
    findings: severities.map((severity, i) => ({
      id: `F-00${i + 1}`,
      severity,
      title: `Example finding ${i + 1}`,
      due: `2026-1${i % 3}-15`,
      ...(i % 2 ? { owner: 'Team A' } : {}),
      ...more,
    })),
    debug: { level: 3 },
  },
})

function folder(app: App): string {
  const at = join(app.data, 'packages')
  mkdirSync(join(at, 'Example', 'Scans'), { recursive: true })
  writeFileSync(join(at, 'Example', 'Scans', 'scan.json'), JSON.stringify(sample()))
  writeFileSync(join(at, 'Example', 'Scans', 'scan-new.json'), JSON.stringify(sample({ team: 'Blue' })))
  return at
}

async function begin(app: App, page: Page, settings: object = {}) {
  await app.start(settings, folder(app)).catch(() => undefined)
  const library = page.getByRole('button', { name: 'Library', exact: true })
  if (!(await page.getByRole('tree').isVisible())) await library.click()
  await app.open('Example', 'Scans', 'scan.json')
  await page.getByRole('button', { name: 'Build a view' }).first().click()
  await expect(page.getByRole('heading', { name: 'Step 1 of 5: Sample' })).toBeFocused()
}

const next = (page: Page) => page.getByRole('button', { name: /^Next: / }).click()
const preview = (page: Page) => page.getByRole('region', { name: 'Preview' })

test('pressing Next through every step gives a view that works', async ({ app, page }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await begin(app, page)
  await expect(page.getByText(/Findings: a list/)).toBeVisible()
  for (const step of ['Content', 'Layout', 'Details', 'Save']) {
    await app.checkFit()
    await app.checkAccessible()
    await next(page)
    await expect(page.getByRole('heading', { name: new RegExp(`of 5: ${step}`) })).toBeFocused()
  }
  await app.checkAccessible()
  await page.getByLabel('Name', { exact: true }).fill('Example scans')
  await expect(page.getByLabel('Id', { exact: true })).toHaveValue('local/example-scans')
  await page.getByRole('button', { name: 'Show YAML' }).click()
  await expect(page.getByRole('region', { name: 'The view as YAML' })).toContainText('local/example-scans')
  await expect(page.getByText('The view is ready to save.')).toBeVisible()
  await page.getByRole('button', { name: 'Save view' }).click()

  // It shows at once, and the other file of the folder uses it too.
  await expect(page.getByRole('tab', { name: 'Document' })).toBeFocused()
  await expect(page.getByLabel('View', { exact: true })).toHaveValue('local/example-scans')
  await expect(page.getByText('F-001')).toBeVisible()
  await app.row('scan-new.json').click()
  await expect(page.getByText('Not shown: Team.', { exact: false })).toBeVisible()

  // The new field joins the view with one button.
  await page.getByRole('button', { name: 'Add the new fields to this view' }).click()
  await expect(page.getByText('One new field was added')).toBeVisible()
  await page.getByRole('button', { name: 'Fields of Findings' }).click()
  await page.getByLabel('Team', { exact: true }).selectOption('Column')
  await expect(preview(page).getByText('Blue').first()).toBeVisible()
  await page.getByRole('button', { name: '5 Save' }).click()
  await page.getByRole('button', { name: 'Save changes' }).click()
  await expect(page.getByRole('columnheader', { name: /Team/ })).toBeVisible()
  await expect(page.getByText(/Not shown:/)).toHaveCount(0)
})

test('content, order, names, categories and charts show in the preview', async ({ app, page }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await begin(app, page)
  await next(page)
  const debug = page.getByRole('checkbox', { name: 'Debug' })
  await debug.uncheck()
  await expect(preview(page).getByRole('heading', { name: 'Debug' })).toHaveCount(0)
  await page.getByRole('button', { name: 'Undo' }).click()
  await expect(debug).toBeChecked()
  await expect(preview(page).getByRole('heading', { name: 'Debug' })).toBeVisible()
  await page.getByRole('button', { name: 'Redo' }).click()
  await expect(debug).not.toBeChecked()

  await next(page)
  await page.getByRole('button', { name: 'Categories of Findings' }).click()
  await page.getByRole('button', { name: 'Add a category' }).click()
  await page.getByLabel('Name of category 1').fill('Urgent')
  await page.getByLabel('Field of Urgent, rule 1, test 1').selectOption('Severity')
  await page.getByLabel('Kind of Urgent, rule 1, test 1').selectOption('is')
  await page.getByLabel('Value of Urgent, rule 1, test 1').fill('high')
  await page.getByRole('button', { name: 'Add charts of Findings' }).click()
  await page.getByRole('button', { name: 'Charts of Findings charts' }).click()
  await page.getByRole('button', { name: 'Add a number or chart' }).click()
  await page.getByLabel(/^Name of chart/).last().fill('Urgent or not')
  await page.getByLabel(/^Shown as/).last().selectOption('Bars')
  await page.getByLabel('One bar for each').last().selectOption('Urgent')
  const chart = preview(page).locator('.card', { hasText: 'Urgent or not' })
  await expect(chart).toContainText('Yes')
  await expect(chart).toContainText('6')
  await app.checkAccessible()

  await next(page)
  await page.getByRole('button', { name: 'Columns of Findings' }).click()
  await page.getByLabel('Show Severity as', { exact: true }).selectOption('Colored label')
  await page.getByRole('button', { name: /Names and colors for the values of Severity/ }).click()
  await page.getByLabel('Name for high in Severity').fill('Act now')
  await page.getByLabel('Color for high in Severity').selectOption('Red')
  await expect(preview(page).getByText('Act now').first()).toBeVisible()
  await app.checkAccessible()
})

test('another layout and back keeps the columns, and the keyboard keeps its place', async ({ app, page }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await begin(app, page)
  await next(page)
  const layout = page.getByLabel(/^Show Findings as/)
  await layout.selectOption('Cards')
  await expect(preview(page).getByRole('columnheader')).toHaveCount(0)
  // Another step, and back.
  await next(page)
  await page.getByRole('button', { name: '2 Content' }).click()
  await layout.selectOption('Table')
  await expect(preview(page).getByRole('columnheader', { name: 'Severity' })).toBeVisible()

  await next(page)
  await page.getByRole('button', { name: 'Categories of Findings' }).click()
  await page.getByRole('button', { name: 'Add a category' }).click()
  await page.getByRole('button', { name: 'Add a category' }).click()
  await page.getByRole('button', { name: 'Remove New category' }).first().focus()
  await page.keyboard.press('Enter')
  await expect(page.getByLabel(/^Name of category/)).toHaveCount(1)
  expect(await page.evaluate(() => document.activeElement?.closest('.builder-edit') !== null)).toBe(true)
})

test('a value can lead to another file, and the link shows in the preview', async ({ app, page }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await begin(app, page)
  await page.getByRole('button', { name: '4 Details' }).click()
  await page.getByRole('button', { name: 'Add a link to another file' }).click()
  await page.getByLabel('From: link 1').selectOption('Severity')
  await page.getByLabel('Words for it: link 1').fill('Open the plan')
  await expect(page.getByLabel('To the: link 1')).toHaveValue('SSP')
  await app.checkAccessible()
  await page.getByRole('button', { name: '5 Save' }).click()
  await expect(page.getByRole('button', { name: 'Save view' })).toBeEnabled()
  await page.getByRole('button', { name: 'Save view' }).click()
  await expect(page.getByLabel('View', { exact: true })).toHaveValue('local/scan')
  await page.getByRole('button', { name: 'F-001' }).click()
  // This system has no such file, which is said plainly.
  await page.getByRole('button', { name: 'high: Open the plan' }).click()
  await expect(page.getByText('This system has no file of that kind in the library.')).toBeVisible()
})

test('a mistake is explained, and leaving asks first', async ({ app, page }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await begin(app, page)
  await page.getByRole('button', { name: '5 Save' }).click()
  await page.getByLabel('Id', { exact: true }).fill('Not An Id')
  await expect(page.getByText('Correct this before you save:')).toBeVisible()
  await expect(page.getByRole('button', { name: 'Save view' })).toBeDisabled()
  await page.getByRole('button', { name: 'Close without saving' }).click()
  const dialog = page.getByRole('dialog', { name: 'Leave these changes?' })
  await dialog.getByRole('button', { name: 'Keep editing' }).click()
  await expect(page.getByLabel('Id', { exact: true })).toHaveValue('Not An Id')
  await page.getByRole('button', { name: 'Close without saving' }).click()
  await dialog.getByRole('button', { name: 'Discard changes' }).click()
  await expect(page.getByRole('tab', { name: 'Outline' })).toBeFocused()
})

test('a view can be exported as a file, and deleted in Settings', async ({ app, page }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await begin(app, page)
  const to = join(app.data, 'mine.yaml')
  await app.host({ save: to })
  await page.getByRole('button', { name: '5 Save' }).click()
  await page.getByRole('button', { name: 'Save a copy as a file...' }).click()
  await expect(page.getByText('Saved a copy as')).toBeVisible()
  expect(readFileSync(to, 'utf8')).toContain('datasets:')
  await page.getByLabel('Name', { exact: true }).fill('Short lived')
  await page.getByRole('button', { name: 'Save view' }).click()
  await expect(page.getByLabel('View', { exact: true })).toHaveValue('local/short-lived')
  await page.getByRole('button', { name: 'Settings' }).click()
  await page.getByRole('button', { name: 'Delete the view Short lived' }).click()
  await page.getByRole('button', { name: /^Delete the view .* now$/ }).click()
  await expect(page.getByText('local/short-lived')).toHaveCount(0)
  await app.checkAccessible()
})

for (const [width, height, scale] of [
  [960, 640, 90],
  [960, 640, 160],
  [1440, 900, 100],
  [1440, 900, 160],
] as const) {
  for (const theme of process.env.LOOK ? ['light', 'dark'] : ['light']) {
    test(`the builder fits at ${width} by ${height} and ${scale} percent, ${theme}`, async ({ app, page }) => {
      await page.setViewportSize({ width, height })
      await begin(app, page, { 'ui.theme': theme, 'ui.textScale': scale })
      const look = (name: string) =>
        process.env.LOOK
          ? page.screenshot({ path: `test-results/look/builder-${theme}-${width}-${scale}-${name}.png` })
          : null
      await look('1')
      await next(page)
      await page.getByRole('button', { name: 'Fields of Findings' }).click()
      await expect(page.getByLabel('Severity', { exact: true })).toBeVisible()
      await app.checkFit()
      await look('2')
      await next(page)
      await page.getByRole('button', { name: 'Table options of Findings' }).click()
      await page.getByRole('button', { name: 'Add charts of Findings' }).click()
      await page.getByRole('button', { name: 'Charts of Findings charts' }).click()
      await page.getByRole('button', { name: 'Categories of Findings' }).click()
      await page.getByRole('button', { name: 'Add a category' }).click()
      await app.checkFit()
      await look('3')
      await next(page)
      await page.getByRole('button', { name: 'Add a link to another file' }).click()
      await app.checkFit()
      await look('link')
      await page.getByRole('button', { name: 'Columns of Findings' }).click()
      await app.checkFit()
      await look('4')
      await next(page)
      await app.checkFit()
      await look('5')
      const toggle = page.getByRole('button', { name: 'Show preview' })
      if (await toggle.isVisible()) {
        await toggle.click()
        await expect(preview(page)).toBeVisible()
        await app.checkFit()
        await look('preview')
      }
    })
  }
}
