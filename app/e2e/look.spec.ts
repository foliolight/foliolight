// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { expect, test } from './app'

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
        await app.start({ 'ui.theme': theme, 'ui.textScale': scale }).catch(() => undefined)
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
    }
  }
}
