// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { cpSync, mkdirSync } from 'node:fs'
import { join } from 'node:path'
import { expect, root, test } from './app'

// Pictures of the main screens for a person to look at. Only run on request.
test.skip(!process.env.LOOK, 'set LOOK to take screenshots')

const out = (name: string) => `test-results/look/${name}.png`

for (const theme of ['light', 'dark']) {
  for (const [width, height] of [
    [960, 640],
    [1440, 900],
  ] as const) {
    for (const scale of [100, 160]) {
      const name = `${theme}-${width}-${scale}`
      test(name, async ({ app, page }) => {
        await page.setViewportSize({ width, height })
        await page.goto(app.url)
        await expect(page.getByRole('button', { name: 'Choose a folder...' })).toBeVisible()
        await app.start({ 'ui.theme': theme, 'ui.textScale': scale })
        await page.screenshot({ path: out(`${name}-start`) })
        const library = page.getByRole('button', { name: 'Library', exact: true })
        const tree = page.getByRole('tree', { name: 'Systems and files' })
        if (!(await tree.isVisible())) await library.click()
        await app.row('Aster Example Cloud').click()
        await app.row(/^SSP/).click()
        await page.screenshot({ path: out(`${name}-library`) })
        await app.row(/ssp-2026-10/).click()
        await page.getByRole('searchbox', { name: 'Find in this file' }).fill('title')
        await page.keyboard.press('Enter')
        await expect(page.getByText(/^1 of /)).toBeVisible()
        await page.screenshot({ path: out(`${name}-outline`) })
        await page.getByRole('tab', { name: 'Source' }).click()
        await expect(page.getByText(/\d lines/)).toBeVisible()
        await page.getByRole('button', { name: /SHA-256/ }).click()
        await page.getByRole('textbox', { name: /Compare/ }).fill('a'.repeat(64))
        await expect(page.getByText(/Does not match/)).toBeVisible()
        await page.screenshot({ path: out(`${name}-source`) })
        await page.keyboard.press('Escape')
        await page.getByRole('button', { name: 'Settings' }).click()
        await page.screenshot({ path: out(`${name}-settings`) })
      })

      test(`${name} comments`, async ({ app, page }) => {
        await page.setViewportSize({ width, height })
        const folder = join(app.data, 'packages')
        const from = join(root, 'fixtures/library/Cobalt Example Systems/POAM')
        const to = join(folder, 'Cobalt', 'POAM')
        mkdirSync(to, { recursive: true })
        for (const file of ['poam-v1-2026-07.yaml', 'poam-v2-2026-08.yaml']) cpSync(join(from, file), join(to, file))
        const settings = { 'ui.theme': theme, 'ui.textScale': scale, 'comments.author': 'R. Reviewer' }
        await app.start(settings, folder)
        const items = '/plan-of-action-and-milestones/poam-items'
        const file = { library: 'packages', path: 'Cobalt/POAM/poam-v1-2026-07.yaml' }
        const { session } = (await app.call('open', file)) as { session: number }
        for (let i = 0; i < 6; i += 1) {
          const words = { text: `Please check item ${i + 1}. The **planned date** is earlier than the start.`, tags: ['dates'] }
          await app.call('commentAdd', { session, address: `${items}/${i}`, status: 'open', severity: 'moderate', ...words })
        }
        const library = page.getByRole('button', { name: 'Library', exact: true })
        const tree = page.getByRole('tree', { name: 'Systems and files' })
        if (!(await tree.isVisible())) await library.click()
        await app.row('Cobalt').click()
        await app.row(/^POAM/).click()
        await app.row(/v2-2026-08/).click()
        await expect(page.getByText(/^6 comments/)).toBeVisible()
        await page.getByRole('treeitem', { name: /poam-items/ }).click()
        await page.keyboard.press('ArrowRight')
        await page.keyboard.press('ArrowDown')
        await page.screenshot({ path: out(`${name}-comments-outline`) })
        const comments = page.getByRole('tab', { name: 'Comments (6)' })
        if (!(await comments.isVisible())) await page.getByRole('button', { name: 'Details and comments' }).click()
        await comments.click()
        await page.screenshot({ path: out(`${name}-comments`) })
        await page.getByRole('group', { name: 'Show comments on' }).getByRole('button', { name: /^All/ }).click()
        await page.getByRole('heading', { name: 'Not found in this version' }).scrollIntoViewIfNeeded()
        await page.screenshot({ path: out(`${name}-comments-lost`) })
        await page.getByRole('button', { name: 'Add comment' }).click()
        await expect(page.getByRole('dialog')).toBeVisible()
        await page.screenshot({ path: out(`${name}-comments-notice`) })
        await page.getByRole('button', { name: 'Continue' }).click()
        await page.getByRole('textbox', { name: 'Comment', exact: true }).fill('A new one')
        await page.screenshot({ path: out(`${name}-comments-form`) })
        await app.checkFit()
      })

      test(`${name} views`, async ({ app, page }) => {
        await page.setViewportSize({ width, height })
        const folder = join(app.data, 'packages')
        for (const format of [
          'vulnerability-detail-report',
          'security-decision-record',
          'incident-report',
          'accepted-vulnerability-info',
        ]) {
          mkdirSync(join(folder, 'Example', format), { recursive: true })
          cpSync(join(root, 'fixtures/formats', format, 'valid.json'), join(folder, 'Example', format, `${format}.json`))
        }
        await app.start({ 'ui.theme': theme, 'ui.textScale': scale }, folder)
        const library = page.getByRole('button', { name: 'Library', exact: true })
        const tree = page.getByRole('tree', { name: 'Systems and files' })
        const open = async (format: string) => {
          if (!(await tree.isVisible())) await library.click()
          await expect(app.row('Example')).toBeVisible()
          if ((await app.row('Example').getAttribute('aria-expanded')) !== 'true') await app.row('Example').click()
          await app.row(format).first().click()
          await app.row(`${format}.json`).click()
        }
        await open('vulnerability-detail-report')
        await expect(page.getByRole('heading', { name: /^Matches/ })).toBeVisible()
        await page.screenshot({ path: out(`${name}-suggestion`) })
        await page.getByRole('button', { name: 'Just this file' }).click()
        await expect(page.locator('.tile').first()).toBeVisible()
        await expect(page.getByRole('button', { name: /^Structure:/ })).toBeVisible()
        await page.screenshot({ path: out(`${name}-dashboard`) })
        await page.locator('.card').nth(2).scrollIntoViewIfNeeded()
        await page.screenshot({ path: out(`${name}-dashboard-2`) })
        await page.locator('.columns').scrollIntoViewIfNeeded()
        await page.screenshot({ path: out(`${name}-dashboard-3`) })
        await page.getByRole('button', { name: 'Show all as tables' }).click()
        await page.screenshot({ path: out(`${name}-numbers`) })
        await page.locator('.tile').nth(1).click()
        await page.locator('.row-button').first().click()
        await expect(page.locator('.details .field-list')).toBeVisible()
        await page.screenshot({ path: out(`${name}-table`) })
        await page.keyboard.press('Escape')
        await page.getByRole('button', { name: 'Chart', exact: true }).click()
        await page.getByLabel('Chart this column').selectOption('Detection source')
        await expect(page.getByRole('group', { name: 'Records by Detection source' })).toBeVisible()
        await page.getByRole('button', { name: 'Show Records by Detection source as a chart' }).click()
        await page.locator('.column-chart').scrollIntoViewIfNeeded()
        await page.screenshot({ path: out(`${name}-column-chart`) })
        await app.checkFit()
        await page.getByLabel('Chart this column').selectOption('Detected')
        await expect(page.getByRole('group', { name: 'Records by Detected' })).toBeVisible()
        await page.locator('.column-chart').scrollIntoViewIfNeeded()
        await page.screenshot({ path: out(`${name}-column-dates`) })
        await page.getByRole('button', { name: 'Chart', exact: true }).click()
        await page.getByRole('button', { name: 'Export...' }).click()
        await page.getByRole('radio', { name: 'CSV (.csv)' }).check()
        await page.screenshot({ path: out(`${name}-export`) })
        const inside = join(folder, 'Example/vulnerability-detail-report', 'list.csv')
        await app.host({ save: inside })
        await page.getByRole('button', { name: 'Choose where to save...' }).click()
        await expect(page.getByRole('button', { name: 'Save here anyway' })).toBeVisible()
        await page.screenshot({ path: out(`${name}-export-inside`) })
        await app.host({ save: join(app.data, `${name}.csv`) })
        await page.getByRole('button', { name: 'Choose another folder...' }).click()
        await expect(page.getByText(/^Saved/)).toBeVisible()
        await page.screenshot({ path: out(`${name}-export-done`) })
        await page.getByRole('button', { name: 'Done' }).click()
        await page.keyboard.press('Escape')
        await open('accepted-vulnerability-info')
        await page.getByRole('button', { name: 'Just this file' }).click()
        await expect(page.locator('.tile').first()).toBeVisible()
        await page.getByRole('button', { name: 'View options' }).click()
        await page.screenshot({ path: out(`${name}-accepted`) })
        await page.keyboard.press('Escape')
        await open('security-decision-record')
        await page.getByRole('button', { name: 'Just this file' }).click()
        await expect(page.locator('.page')).toBeVisible()
        await page.waitForTimeout(400)
        await page.screenshot({ path: out(`${name}-decisions`) })
        await page.locator('.pages [role=tab]').last().click()
        await page.waitForTimeout(400)
        await page.screenshot({ path: out(`${name}-decisions-2`) })
        cpSync(
          join(root, 'fixtures/library/Cobalt Example Systems/VulnReports/vuln-report-2026-09.csv'),
          join(folder, 'Example/incident-report/list.csv'),
        )
        await open('incident-report')
        await page.getByRole('button', { name: 'Just this file' }).click()
        await page.waitForTimeout(400)
        await page.screenshot({ path: out(`${name}-incident`) })
        if (!(await tree.isVisible())) await library.click()
        await page.keyboard.press('F5')
        await app.row('list.csv').click()
        await expect(page.locator('.data-table')).toBeVisible()
        await page.waitForTimeout(400)
        await page.screenshot({ path: out(`${name}-plain-table`) })
        await app.checkFit()
      })
    }
  }
}
