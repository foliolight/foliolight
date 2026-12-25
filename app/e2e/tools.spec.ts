// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { cpSync, mkdirSync } from 'node:fs'
import { join } from 'node:path'
import { expect, root, test } from './app'

const files = [
  { name: 'scan.sarif', from: 'sarif/valid.sarif', view: 'SARIF Results', tile: /^Results 48/, table: 'Results' },
  { name: 'parts.json', from: 'cyclonedx/valid.json', view: 'CycloneDX Bill of Materials', tile: /^Components 36/, table: 'Components' },
  { name: 'parts.xml', from: 'cyclonedx-xml/valid.xml', view: 'CycloneDX Bill of Materials (XML)', tile: /^Components 36/, table: 'Components' },
  { name: 'packages.json', from: 'spdx/valid.json', view: 'SPDX Document', tile: /^Packages 24/, table: 'Packages' },
  { name: 'changes.json', from: 'significant-change-list/valid.json', view: 'Significant Change Notifications (list)', tile: /^Notifications 12/, table: null },
  { name: 'keys.json', from: 'json-web-key-set/valid.json', view: 'JSON Web Key Set', tile: null, table: null },
]

for (const { name, from, view, tile, table } of files) {
  for (const theme of process.env.LOOK ? ['light', 'dark'] : ['light']) {
    test(`${name} is shown with its own view (${theme})`, async ({ app, page }) => {
      if (process.env.LOOK) await page.setViewportSize({ width: 1440, height: 900 })
      const folder = join(app.data, 'packages')
      mkdirSync(join(folder, 'Example/Tools'), { recursive: true })
      cpSync(join(root, 'fixtures/formats', from), join(folder, 'Example/Tools', name))
      await app.start({ 'ui.theme': theme }, folder)
      await app.open('Example', 'Tools', name)
      await expect(page.getByRole('heading', { name: view }).first()).toBeVisible()
      await page.getByRole('button', { name: 'Just this file' }).click()
      if (tile) await expect(page.locator('.tile', { hasText: tile }).or(page.getByRole('button', { name: tile })).first()).toBeVisible()
      await app.checkAccessible()
      await app.checkFit()
      const look = (part: string) =>
        process.env.LOOK && page.screenshot({ path: `test-results/look/tools-${name}-${theme}-${part}.png` })
      await look('overview')
      for (const tab of await page.locator('.pages [role=tab]').all()) {
        await tab.click()
        await expect(page.getByText('Reading records...')).toHaveCount(0)
        await expect(page.locator('.tile, .row-button').first()).toBeVisible()
        await app.checkFit()
        await look(((await tab.textContent()) ?? '').toLowerCase().replaceAll(' ', '-'))
      }
      // A short view is one page, with its table below.
      if (table) await page.locator('.pages').getByRole('tab', { name: table, exact: true }).click()
      await page.locator('.row-button').first().click()
      await expect(page.locator('.details .field-list')).toBeVisible()
      await app.checkAccessible()
      await look('details')
    })
  }
}
