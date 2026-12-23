// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { appendFileSync, cpSync, mkdirSync } from 'node:fs'
import { join } from 'node:path'
import type { Page } from '@playwright/test'
import { expect, root, test, type App } from './app'

const DASHBOARD = join(root, 'packs/examples/example-publisher.vuln-report-dashboard')
const NOTICES = join(root, 'packs/examples/example-publisher.program-json-artifacts')

function folder(app: App): string {
  const at = join(app.data, 'packages')
  mkdirSync(join(at, 'Example', 'Reports'), { recursive: true })
  cpSync(join(DASHBOARD, 'docs/sample-report.json'), join(at, 'Example', 'Reports', 'report.json'))
  return at
}

async function packs(page: Page) {
  await page.getByRole('button', { name: 'Settings' }).click()
  await page.getByRole('button', { name: 'Manage view packs…' }).click()
  await expect(page.getByRole('dialog', { name: 'View packs' })).toBeVisible()
}

async function done(page: Page) {
  await page.getByRole('button', { name: 'Done' }).click()
  await expect(page.getByRole('button', { name: 'Manage view packs…' })).toBeFocused()
  await page.getByRole('button', { name: 'Done' }).click()
  await expect(page.getByRole('button', { name: 'Settings' })).toBeFocused()
}

test('a pack is added, used for the open file, and removed', async ({ app, page }) => {
  await app.start({}, folder(app))
  await app.open('Example', 'Reports', 'report.json')
  await expect(page.getByRole('tab', { name: 'Document' })).toHaveCount(0)
  await app.host({ folder: DASHBOARD })
  await packs(page)
  await page.getByRole('button', { name: 'Add a pack from a folder…' }).click()
  const offer = page.getByRole('region', { name: 'Pack to install' })
  await expect(offer.getByRole('heading')).toBeFocused()
  await expect(offer.getByText('Not signed. Nothing shows who made it')).toBeVisible()
  await offer.getByText('Notes from the publisher').click()
  await expect(offer.getByText('A small pack to copy from.')).toBeVisible()
  await app.checkAccessible()
  await offer.getByRole('button', { name: 'Install anyway' }).click()
  await expect(page.getByText('Example vulnerability dashboard is installed.')).toBeVisible()
  await done(page)
  await page.getByRole('button', { name: /Use this view|Use Example/ }).first().click()
  await expect(page.getByRole('tab', { name: 'Document' })).toBeVisible()
  await packs(page)
  await page.getByRole('button', { name: 'Remove Example vulnerability dashboard 1.0.0' }).click()
  await page.getByRole('button', { name: /^Keep Example/ }).click()
  await expect(page.getByRole('button', { name: 'Remove Example vulnerability dashboard 1.0.0' })).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(page.getByRole('button', { name: /^Keep Example/ })).toBeFocused()
  await page.getByRole('button', { name: /^Remove Example.* now$/ }).click()
  await expect(page.getByText('Example vulnerability dashboard was removed.')).toBeVisible()
  await done(page)
  await expect(page.getByRole('tab', { name: 'Document' })).toHaveCount(0)
})

test('packs in a shared folder, a changed one, and one that is off', async ({ app, page }) => {
  const shared = join(app.data, 'shared')
  cpSync(DASHBOARD, join(shared, 'dashboard'), { recursive: true })
  cpSync(NOTICES, join(shared, 'notices'), { recursive: true })
  appendFileSync(join(shared, 'notices/docs/README.md'), 'more')
  await app.start({}, folder(app))
  await app.host({ folder: shared })
  await packs(page)
  await page.getByRole('button', { name: 'Add a shared folder…' }).click()
  await expect(page.getByText('The folder was added.')).toBeVisible()
  await expect(page.getByText('A pack was changed after it was made, so it is not used')).toBeVisible()
  await expect(page.getByText(/not used until you install it/)).toBeVisible()
  await app.checkAccessible()
  await page.getByRole('button', { name: 'Install Example vulnerability dashboard 1.0.0' }).click()
  await page.getByRole('button', { name: 'Install anyway' }).click()
  await expect(page.getByText('Another copy or a newer version is in use.')).toBeVisible()
  const bundled = page.getByRole('checkbox', { name: 'Views for FedRAMP JSON schemas' })
  await bundled.click()
  await expect(page.getByText('Views for FedRAMP JSON schemas: off.')).toBeVisible()
  await expect(bundled).not.toBeChecked()
  await page.getByRole('button', { name: /^Stop looking in/ }).click()
  await expect(page.getByText('A pack was changed after it was made, so it is not used')).toHaveCount(0)
  // The folder of a pack that is wrong is refused with the reason.
  await app.host({ folder: join(shared, 'notices') })
  await page.getByRole('button', { name: 'Add a pack from a folder…' }).click()
  await expect(page.getByText(/This pack was changed/)).toBeVisible()
  await expect(page.getByText(/docs\/README\.md/)).toBeVisible()
})

for (const [width, height] of [[960, 640], [1440, 900]] as const) {
  for (const textScale of [100, 160]) {
    for (const theme of ['light', 'dark']) {
      test(`packs fit at ${width}x${height}, ${textScale}%, ${theme}`, async ({ app, page }) => {
        const shared = join(app.data, 'shared')
        cpSync(NOTICES, join(shared, 'notices'), { recursive: true })
        await page.setViewportSize({ width, height })
        // The library is folded away in the narrow window.
        await app.start({ 'ui.textScale': textScale, 'ui.theme': theme }, folder(app)).catch(() => undefined)
        await app.host({ folder: shared })
        await packs(page)
        await page.getByRole('button', { name: 'Add a shared folder…' }).click()
        await app.host({ folder: DASHBOARD })
        await page.getByRole('button', { name: 'Add a pack from a folder…' }).click()
        await expect(page.getByRole('region', { name: 'Pack to install' })).toBeVisible()
        await app.checkFit()
        const name = `packs-${width}-${textScale}-${theme}`
        if (process.env.LOOK) await page.screenshot({ path: `test-results/look/${name}.png` })
        await page.getByRole('button', { name: 'Do not install' }).click()
        await page.getByRole('button', { name: 'Add a shared folder…' }).scrollIntoViewIfNeeded()
        await app.checkFit()
        if (process.env.LOOK) await page.screenshot({ path: `test-results/look/${name}-list.png` })
      })
    }
  }
}
