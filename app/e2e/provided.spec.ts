// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { createHash } from 'node:crypto'
import { mkdirSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import type { Page } from '@playwright/test'
import { type App, expect, test } from './app'

const MANIFEST = {
  apiVersion: 'foliolight/schema-pack/v1',
  kind: 'SchemaPack',
  metadata: {
    id: 'example-provider/scans',
    name: 'Example scan views',
    version: '1.0.0',
    license: 'Apache-2.0',
    publisher: { name: 'Example Provider' },
  },
  requires: { foliolight: '>=0.1.0, <2.0.0', viewSchemaApi: 'foliolight/view-schema/v1' },
  schemas: [{ path: 'schemas/scan.view.json' }],
}

const VIEW = {
  apiVersion: 'foliolight/view-schema/v1',
  kind: 'ViewSchema',
  metadata: { id: 'example-provider/scan', name: 'Provider scan', version: '1.0.0' },
  match: { formats: ['json'], all: [{ rootKey: 'scan' }] },
  sections: [{ id: 'scan', label: 'Scan', source: '/scan', layout: 'fields', fields: [{ path: 'title', label: 'Title' }] }],
}

function put(path: string, text: string) {
  mkdirSync(dirname(path), { recursive: true })
  writeFileSync(path, text)
}

/** A package with a report and the provider's views. `changed` edits a view after it was listed. */
async function start(app: App, settings: object = {}, changed = false) {
  const folder = join(app.data, 'packages', 'Example')
  put(join(folder, 'report.json'), JSON.stringify({ scan: { title: 'Weekly scan' } }, null, 1))
  const files = { 'pack.yaml': JSON.stringify(MANIFEST), 'schemas/scan.view.json': JSON.stringify(VIEW) }
  const sums = Object.entries(files).map(([name, text]) => `${createHash('sha256').update(text).digest('hex')}  ${name}\n`)
  for (const [name, text] of Object.entries(files)) put(join(folder, 'foliolight-views', name), text)
  put(join(folder, 'foliolight-views', 'SHA256SUMS'), sums.join(''))
  if (changed) put(join(folder, 'foliolight-views', 'schemas/scan.view.json'), JSON.stringify(VIEW, null, 1))
  await app.start(settings, join(app.data, 'packages'))
  await app.open('Example', 'report.json')
}

const notice = (page: Page, name: string) => page.getByRole('region', { name })

test("the provider's view is offered and used only when chosen", async ({ app, page }) => {
  await start(app)
  const offered = notice(page, 'Suggested by the provider: Provider scan')
  await expect(offered).toContainText('Nothing vouches for it')
  await expect(page.getByRole('treeitem', { name: /foliolight-views/ })).toContainText("Provider's views")
  // Nothing has changed yet.
  await expect(page.getByRole('combobox', { name: 'View' })).not.toHaveValue(/provider:/)
  await app.checkAccessible()
  await offered.getByRole('button', { name: 'Use this view' }).click()
  await expect(page.locator('.page')).toContainText('Weekly scan')
  await expect(offered).toHaveCount(0)
  await expect(page.getByText('From the package, not signed')).toBeVisible()
  await expect(page.getByRole('button', { name: 'Use for this folder' })).toHaveCount(0)
  await expect(page.getByRole('button', { name: 'Build a view' })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Change this view' })).toHaveCount(0)
  await app.checkAccessible()
})

test('a changed pack is not offered and the reason is shown', async ({ app, page }) => {
  await start(app, {}, true)
  const refused = notice(page, "The provider's views are not offered")
  await expect(refused).toContainText('changed after its publisher listed them')
  await expect(refused).toContainText('schemas/scan.view.json')
  await expect(page.getByRole('combobox', { name: 'View' }).locator('optgroup[label="Suggested by the provider"]')).toHaveCount(0)
  await app.checkAccessible()
  await refused.getByRole('button', { name: 'Dismiss' }).click()
  await expect(refused).toHaveCount(0)
})

test('installing the pack while its view is shown keeps the view', async ({ app, page }) => {
  await start(app)
  await notice(page, 'Suggested by the provider: Provider scan').getByRole('button', { name: 'Use this view' }).click()
  await expect(page.getByText('From the package, not signed')).toBeVisible()
  await app.host({ folder: join(app.data, 'packages', 'Example', 'foliolight-views') })
  await page.getByRole('button', { name: 'Settings' }).click()
  await page.getByRole('button', { name: 'Manage view packs…' }).click()
  await page.getByRole('button', { name: 'Add a pack from a folder…' }).click()
  await page.getByRole('button', { name: 'Install anyway' }).click()
  await expect(page.getByText('Example scan views is installed.')).toBeVisible()
  await page.getByRole('button', { name: 'Done' }).click()
  await page.getByRole('button', { name: 'Done' }).click()
  await expect(page.getByRole('combobox', { name: 'View' })).toHaveValue('example-provider/scan')
  await expect(page.locator('.page')).toContainText('Weekly scan')
  await expect(page.getByText('Cannot use this view')).toHaveCount(0)
  await expect(page.getByText('From the package, not signed')).toHaveCount(0)
})

const looks = process.env.LOOK ? ['light', 'dark'] : ['light']
for (const theme of looks) {
  for (const [width, height] of [
    [960, 640],
    [1440, 900],
  ] as const) {
    for (const scale of [100, 160]) {
      for (const changed of [false, true]) {
        const part = changed ? 'refused' : 'offered'
        test(`what came with a package fits (${theme} ${width} ${scale} ${part})`, async ({ app, page }) => {
          await page.setViewportSize({ width, height })
          await start(app, { 'ui.theme': theme, 'ui.textScale': scale }, changed)
          const name = changed ? "The provider's views are not offered" : 'Suggested by the provider: Provider scan'
          await expect(notice(page, name)).toBeVisible()
          if (process.env.LOOK) await page.screenshot({ path: `test-results/look/provided-${theme}-${width}-${scale}-${part}.png` })
          await app.checkFit()
          if (!changed) {
            await notice(page, name).getByRole('button', { name: 'Use this view' }).click()
            await expect(page.locator('.page')).toContainText('Weekly scan')
            if (process.env.LOOK) await page.screenshot({ path: `test-results/look/provided-${theme}-${width}-${scale}-used.png` })
            await app.checkFit()
          }
        })
      }
    }
  }
}
