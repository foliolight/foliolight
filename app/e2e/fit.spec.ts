// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

// Every main screen, at each text size and at the smallest and a usual window:
// nothing runs off the side, covers something else or loses part of its text.

import { cpSync, mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import type { Page } from '@playwright/test'
import { type App, expect, library, root, test } from './app'

const sizes = [
  [960, 640],
  [1440, 900],
] as const
const scales = [90, 100, 130, 160] as const

/** Controls and headings that something else is drawn over, or that are cut. */
function covered(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const found = new Set<string>()
    const modal = document.querySelector('dialog[open]')
    const words = 'button, input, select, textarea, [role=tab], [role=treeitem], h1, h2, h3, h4, label, .tile'
    for (const e of document.querySelectorAll<HTMLElement>(words)) {
      if ((modal && !modal.contains(e)) || e.closest('.sr-only, .lines, [hidden]')) continue
      const style = getComputedStyle(e)
      if (style.visibility === 'hidden' || style.opacity === '0') continue
      const box = e.getBoundingClientRect()
      if (box.width < 2 || box.height < 2) continue
      let [left, top, right, bottom] = [box.left, box.top, box.right, box.bottom]
      // What has scrolled out of its frame is not on screen.
      for (let frame = e.parentElement; frame; frame = frame.parentElement) {
        const s = getComputedStyle(frame)
        if (s.overflowX === 'visible' && s.overflowY === 'visible') continue
        const f = frame.getBoundingClientRect()
        ;[left, top] = [Math.max(left, f.left), Math.max(top, f.top)]
        ;[right, bottom] = [Math.min(right, f.right), Math.min(bottom, f.bottom)]
      }
      ;[left, top] = [Math.max(left, 0), Math.max(top, 0)]
      ;[right, bottom] = [Math.min(right, innerWidth), Math.min(bottom, innerHeight)]
      if (right - left < 6 || bottom - top < 6) continue
      const middle = (top + bottom) / 2
      for (const x of [left + 3, (left + right) / 2, right - 3]) {
        const hit = document.elementFromPoint(x, middle)
        if (!hit || e.contains(hit) || hit.contains(e)) continue
        if (hit.closest('label')?.contains(e) || e.closest('label')?.contains(hit)) continue
        // Drawers and pop-overs are meant to lie over what is behind them, and
        // the builder's buttons stay put while its steps scroll past.
        const above = hit.closest('.drawer, .popover, .builder-foot')
        if (above && !above.contains(e)) continue
        // The handle that resizes a panel lies over its edge.
        if (hit.matches('[role=separator]')) continue
        // Rows pass under the headings of their table while it scrolls.
        if (hit.closest('thead') && !e.closest('thead')) continue
        found.add(`${e.outerHTML.slice(0, 110)} is under ${hit.outerHTML.slice(0, 110)}`)
      }
      const tall = e.scrollHeight > e.clientHeight + 2
      if (tall && style.overflowY !== 'visible' && e.matches('button, [role=tab], h1, h2, h3, h4, label')) {
        found.add(`cut: ${e.outerHTML.slice(0, 110)}`)
      }
    }
    return [...found]
  })
}

/** Set by each test, to name its pictures. */
let size = ''

async function check(app: App, name: string) {
  const { page } = app
  await test.step(name, async () => {
    // Let a size change or an opening panel settle.
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))))
    if (process.env.LOOK) {
      await page.screenshot({ path: `test-results/look/fit-${size}-${name}.png` })
    }
    await app.checkFit()
    expect(await covered(page), name).toEqual([])
  })
}

async function showLibrary(page: Page) {
  const tree = page.getByRole('tree', { name: 'Systems and files' })
  if (!(await tree.isVisible())) await page.getByRole('button', { name: 'Library', exact: true }).click()
}

const formats = join(root, 'fixtures/formats')

/** One system with files of several kinds. */
function mixed(app: App): string {
  const folder = join(app.data, 'packages')
  const put = (path: string, from: string) => {
    mkdirSync(join(folder, path, '..'), { recursive: true })
    cpSync(from, join(folder, path))
  }
  const report = join(formats, 'vulnerability-detail-report/valid.json')
  put('Example/Reports/report-2026-09.json', report)
  put('Example/Reports/report-2026-10.json', report)
  put('Example/POAM/plan.xlsx', join(formats, 'workbook/plan.xlsx'))
  put('Example/POAM/list.csv', join(library, 'Cobalt Example Systems/VulnReports/vuln-report-2026-09.csv'))
  mkdirSync(join(folder, 'Example/Scans'), { recursive: true })
  writeFileSync(join(folder, 'Example/Scans/scan.json'), '{"findings": [{"id": "F-1", "severity": "low"}]}')
  writeFileSync(
    join(folder, 'Example/Reports/notes.md'),
    '# Notes on this report\n\nRead **before** the review.\n\n| Item | Owner |\n|---|---|\n| Scan | A long name that wraps |\n',
  )
  return folder
}

for (const [width, height] of sizes) {
  for (const scale of scales) {
    const at = `${width} by ${height} at ${scale} percent`
    const settings = { 'ui.textScale': scale, 'comments.author': 'R. Reviewer' }

    test(`reading screens fit, ${at}`, async ({ app, page }) => {
      size = `${width}-${scale}`
      await page.setViewportSize({ width, height })
      await page.goto(app.url)
      await app.call('changeSettings', settings)
      await page.reload()
      await expect(page.getByRole('button', { name: 'Choose a folder...' })).toBeVisible()
      await check(app, 'start')
      await app.start(settings)
      await showLibrary(page)
      await app.row('Aster Example Cloud').click()
      await app.row(/^SSP/).click()
      await check(app, 'library')
      await app.row(/ssp-2026-10/).click()
      await expect(page.getByRole('heading', { name: 'ssp-2026-10.json' })).toBeVisible()
      await check(app, 'offer')
      await page.getByRole('button', { name: 'Just this file' }).click()
      await expect(page.locator('.page')).toBeVisible()
      await page.getByRole('tab', { name: 'Outline' }).click()
      await page.getByRole('searchbox', { name: 'Find in this file' }).fill('title')
      await page.keyboard.press('Enter')
      await expect(page.getByText(/^1 of /)).toBeVisible()
      await check(app, 'outline')
      await page.getByRole('tab', { name: 'Source' }).click()
      await expect(page.getByText(/\d lines/)).toBeVisible()
      await page.getByRole('button', { name: /SHA-256/ }).click()
      await check(app, 'source')
      await page.keyboard.press('Escape')
      await page.getByRole('tab', { name: 'Document' }).click()
      await expect(page.locator('.page')).toBeVisible()
      await check(app, 'document')
      await page.getByRole('button', { name: 'Settings' }).click()
      await expect(page.getByRole('dialog')).toBeVisible()
      await check(app, 'settings')
      await page.getByRole('button', { name: 'Manage view packs…' }).click()
      await expect(page.getByRole('dialog', { name: 'View packs' })).toBeVisible()
      await check(app, 'packs')
      await page.keyboard.press('Escape')
      await page.keyboard.press('Escape')
      await page.getByRole('button', { name: 'Help and keyboard shortcuts' }).click()
      await check(app, 'help')
    })

    test(`tables and tools fit, ${at}`, async ({ app, page }) => {
      size = `${width}-${scale}`
      await page.setViewportSize({ width, height })
      await app.start(settings, mixed(app))
      await showLibrary(page)
      await app.row('Example').click()
      await app.row(/^Reports/).click()
      await app.row(/report-2026-10/).click()
      await page.getByRole('button', { name: 'Just this file' }).click()
      await expect(page.locator('.tile').first()).toBeVisible()
      await check(app, 'dashboard')
      await page.locator('.tile').nth(1).click()
      await page.locator('.row-button').first().click()
      await expect(page.locator('.details .field-list')).toBeVisible()
      await check(app, 'table-details')
      await page.keyboard.press('Escape')
      await page.getByRole('button', { name: 'Export...' }).click()
      await check(app, 'export')
      await page.keyboard.press('Escape')
      await page.getByRole('button', { name: 'Compare...' }).click()
      await expect(page.getByRole('status').filter({ hasText: /No differences/ })).toBeVisible()
      await check(app, 'compare')
      await page.getByRole('button', { name: 'Close comparison' }).click()
      await showLibrary(page)
      await app.row(/^Scans/).click()
      await app.row(/scan\.json/).click()
      await page.getByRole('button', { name: 'Build a view' }).first().click()
      await expect(page.getByRole('heading', { name: /Step 1 of 5/ })).toBeVisible()
      await check(app, 'builder-sample')
      await page.getByRole('button', { name: /^Next: / }).click()
      await check(app, 'builder-content')
      await page.getByRole('button', { name: /^Next: / }).click()
      await check(app, 'builder-layout')
    })

    test(`other files fit, ${at}`, async ({ app, page }) => {
      size = `${width}-${scale}`
      await page.setViewportSize({ width, height })
      await app.start(settings, mixed(app))
      await showLibrary(page)
      await app.row('Example').click()
      await app.row(/^Reports/).click()
      await app.row(/notes\.md/).click()
      await expect(page.getByRole('heading', { name: 'Notes on this report' })).toBeVisible()
      await check(app, 'markdown')
      await showLibrary(page)
      await app.row(/^POAM/).click()
      await app.row(/plan\.xlsx/).click()
      await expect(page.locator('.data-table')).toBeVisible()
      await check(app, 'workbook')
      await showLibrary(page)
      await app.row(/list\.csv/).click()
      await expect(page.locator('.data-table')).toBeVisible()
      await check(app, 'csv')
      await page.getByRole('tab', { name: 'Outline' }).click()
      await page.getByRole('treeitem').nth(1).click()
      const comments = page.getByRole('tab', { name: /^Comments/ })
      if (!(await comments.isVisible())) await page.getByRole('button', { name: 'Details and comments' }).click()
      await comments.click()
      await check(app, 'comments')
      await page.getByRole('button', { name: 'Add comment' }).click()
      await expect(page.getByRole('dialog')).toBeVisible()
      await check(app, 'comment-notice')
      await page.getByRole('button', { name: 'Continue' }).click()
      await check(app, 'comment-form')
    })

    test(`the review of new files fits, ${at}`, async ({ app, page }) => {
      size = `${width}-${scale}`
      await page.setViewportSize({ width, height })
      await app.host({ folder: mixed(app) })
      await app.call('changeSettings', settings)
      await page.goto(app.url)
      await page.getByRole('button', { name: 'Choose a folder...' }).click()
      await expect(page.locator('.review-row').first()).toBeVisible()
      await check(app, 'review')
    })
  }
}
