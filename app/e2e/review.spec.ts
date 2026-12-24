// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { cpSync, mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import type { Page } from '@playwright/test'
import { type App, expect, root, test } from './app'

const formats = join(root, 'fixtures/formats')

function put(folder: string, path: string, format: string, file = 'valid.json') {
  mkdirSync(join(folder, path, '..'), { recursive: true })
  cpSync(join(formats, format, file), join(folder, path))
}

/** One system with a matching folder, a near miss and an unknown file. */
function library(app: App): string {
  const folder = join(app.data, 'packages')
  put(folder, 'Example/VDR/vdr-2026-09.json', 'vulnerability-detail-report')
  put(folder, 'Example/VDR/vdr-2026-10.json', 'vulnerability-detail-report')
  put(folder, 'Example/Decisions/decisions.json', 'security-decision-record', 'missing-field.json')
  mkdirSync(join(folder, 'Example/Notes'), { recursive: true })
  writeFileSync(join(folder, 'Example/Notes/notes.json'), '{"note": "nothing known"}')
  return folder
}

/** Add the library with the window's own button, as a person would. */
async function add(app: App, page: Page, folder: string, settings: object = {}) {
  await app.host({ folder })
  await app.call('changeSettings', settings)
  await page.goto(app.url)
  await page.getByRole('button', { name: 'Choose a folder...' }).click()
}

test('a library just added is reviewed, and confirmed with one button', async ({ app, page }) => {
  await add(app, page, library(app))
  await expect(page.getByRole('heading', { level: 1, name: 'Review files for Example' })).toBeVisible()
  const rows = page.locator('.review-row')
  await expect(rows).toHaveCount(3)
  const vdr = rows.filter({ hasText: 'vdr-2026-09.json' })
  await expect(vdr).toContainText('Matches')
  await expect(vdr).toContainText('Vulnerability Detail Report')
  const decisions = rows.filter({ hasText: 'decisions.json' })
  await expect(decisions).toContainText('Looks like')
  await expect(decisions).toContainText('Missing field')
  const notes = rows.filter({ hasText: 'notes.json' })
  await expect(notes).toContainText('Not recognized')
  await app.checkAccessible()
  await app.checkFit()

  await page.getByRole('button', { name: 'Confirm 2 matching files' }).click()
  await expect(vdr).toContainText('Using Vulnerability Detail Report')
  // The button is gone, and the keyboard is still somewhere useful.
  await expect.poll(() => page.evaluate(() => document.activeElement?.tagName)).toBe('BUTTON')
  // Nothing else was accepted along with it.
  await expect(decisions.getByRole('button', { name: /^Use this view/ })).toBeVisible()
  await decisions.getByRole('button', { name: /^Use this view/ }).click()
  await expect(decisions).toContainText('Using Security Decision Record')
  await notes.getByRole('button', { name: /^Skip/ }).click()
  await expect(notes).toContainText('Skipped. No view chosen.')
  await app.checkAccessible()
  await page.getByRole('button', { name: 'Done' }).click()

  await expect(page.getByRole('button', { name: /new (system|folder)/i })).toHaveCount(0)
  await app.open('Example', 'VDR', 'vdr-2026-10.json')
  await expect(page.getByRole('button', { name: /^Records/ })).toBeVisible()
})

test('files can be read before reviewing, and the notice stays', async ({ app, page }) => {
  await add(app, page, library(app))
  await expect(page.locator('.review-row')).toHaveCount(3)
  await page.getByRole('button', { name: 'Open library now' }).click()
  const notice = page.getByRole('button', { name: 'New system found. Review its files' })
  await expect(notice).toBeVisible()
  await expect(page.getByRole('status').filter({ hasText: 'New system found' })).toHaveCount(1)
  await app.open('Example', 'Notes', 'notes.json')
  await page.reload()
  await notice.click()
  await expect(page.locator('.review-row')).toHaveCount(3)
  await page.getByRole('button', { name: 'Skip the rest' }).click()
  await page.getByRole('button', { name: 'Done' }).click()
  await expect(notice).toHaveCount(0)
  await page.reload()
  await expect(page.getByRole('tree', { name: 'Systems and files' })).toBeVisible()
  await expect(notice).toHaveCount(0)
})

test('a new folder is noticed on refresh, and another view can be chosen', async ({ app, page }) => {
  const folder = library(app)
  await add(app, page, folder)
  await page.getByRole('button', { name: 'Skip the rest' }).click()
  await page.getByRole('button', { name: 'Done' }).click()
  put(folder, 'Example/Incidents/incident.json', 'incident-report')
  await page.getByRole('button', { name: 'Refresh library (F5)' }).click()
  await page.getByRole('button', { name: 'New folder found. Review its files' }).click()
  const rows = page.locator('.review-row')
  await expect(rows).toHaveCount(1)
  await rows.getByRole('button', { name: /^Change view/ }).click()
  await rows.getByRole('combobox', { name: 'View' }).selectOption({ label: 'Advisor Information' })
  await rows.getByRole('button', { name: /^Use this view/ }).click()
  await expect(rows).toContainText('Using Advisor Information')
})

test.describe('pictures of the review screen', () => {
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
        await add(app, page, library(app), { 'ui.theme': theme, 'ui.textScale': scale })
        await expect(page.locator('.review-row')).toHaveCount(3)
        const name = `test-results/look/review-${theme}-${width}-${scale}`
        await page.screenshot({ path: `${name}.png` })
        await page.locator('.review-row').last().scrollIntoViewIfNeeded()
        await page.screenshot({ path: `${name}-2.png` })
        await app.checkFit()
        await page.getByRole('button', { name: 'Open library now' }).click()
        await page.screenshot({ path: `${name}-notice.png` })
        await app.checkFit()
      })
    }
  }
})

test('a view can be built for an unknown file from the review', async ({ app, page }) => {
  await add(app, page, library(app))
  await page.getByRole('button', { name: /^Build a view from .*Notes/ }).click()
  await expect(page.getByRole('heading', { name: 'Step 1 of 5: Sample' })).toBeFocused()
  await expect(page.getByRole('heading', { name: 'notes.json' })).toBeVisible()
})
