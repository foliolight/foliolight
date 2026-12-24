// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { cpSync, mkdirSync } from 'node:fs'
import { join } from 'node:path'
import { expect, root, test, type App } from './app'

const sizes = [
  { width: 960, height: 640 },
  { width: 1440, height: 900 },
]
const looks = process.env.LOOK
  ? ['light', 'dark'].flatMap((theme) => sizes.flatMap((size) => [100, 160].map((scale) => ({ theme, size, scale }))))
  : [
      { theme: 'light', size: sizes[1], scale: 100 },
      { theme: 'light', size: sizes[0], scale: 160 },
    ]

async function openPlan(app: App, settings: object = {}) {
  const folder = join(app.data, 'packages')
  mkdirSync(join(folder, 'Example/POAM'), { recursive: true })
  cpSync(join(root, 'fixtures/formats/workbook/plan.xlsx'), join(folder, 'Example/POAM/plan.xlsx'))
  await app.start(settings, folder)
  await app.open('Example', 'POAM', 'plan.xlsx')
}

for (const { theme, size, scale } of looks) {
  test(`a workbook shows its sheets as tables (${theme} ${size?.width} ${scale})`, async ({ app, page }) => {
    if (size) await page.setViewportSize(size)
    await openPlan(app, { 'ui.theme': theme, 'ui.textScale': scale })
    const look = (part: string) =>
      process.env.LOOK && page.screenshot({ path: `test-results/look/workbook-${theme}-${size?.width}-${scale}-${part}.png` })
    const table = page.locator('.data-table')
    await expect(table).toBeVisible()
    await expect(table.locator('thead button').first()).toHaveText('POAM ID')
    await expect(page.locator('.table-count')).toHaveText(/^24 /)
    await expect(page.getByText('Example plan of action and milestones')).toBeVisible()
    await expect(page.getByText('Foliolight calculates nothing.')).toBeVisible()
    await expect(page.getByText('Excel hides these sheets')).toBeVisible()
    await expect(page.getByRole('tab', { name: 'Source' })).toHaveCount(0)
    await look('open')
    await app.checkFit()
    await app.checkAccessible()
    await page.getByRole('button', { name: /^(Dismiss|Close|Hide)/ }).first().click()
    await look('table')
  })
}
