// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { expect, test } from './app'

test('an OSCAL plan shows its picture and follows its links', async ({ app, page }) => {
  await app.start()
  await app.row('Aster Example Cloud').click()
  await app.row(/^SSP/).click()
  await app.row(/ssp-2026-10\.json/).click()
  await page.getByRole('button', { name: 'Use this view for the folder' }).click()
  await expect(page.getByRole('tab', { name: 'Document' })).toHaveAttribute('aria-selected', 'true')
  await app.checkAccessible()

  await page.getByRole('tab', { name: 'People' }).click()
  const person = page.getByRole('button', { name: 'System Owner' }).first()
  await expect(person).toBeVisible()
  await person.click()
  await expect(page.getByRole('tab', { name: 'Outline' })).toHaveAttribute('aria-selected', 'true')

  await page.getByRole('tab', { name: 'Document' }).click()
  await page.getByRole('tab', { name: 'Attachments' }).click()
  await page.getByRole('row', { name: /Authorization Boundary Diagram \(Inline PNG\)/ }).click()
  const picture = page.getByRole('img', { name: 'boundary-inline.png' })
  await expect(picture).toBeVisible()
  await expect.poll(() => picture.evaluate((img) => (img as HTMLImageElement).naturalWidth)).toBe(48)
  await app.checkAccessible()
})

for (const [theme, width, height, scale] of [
  ['light', 1440, 900, 100],
  ['dark', 1440, 900, 100],
  ['light', 960, 640, 100],
  ['dark', 960, 640, 160],
] as const) {
  test(`pictures of OSCAL views ${theme} ${width} ${scale}`, async ({ app, page }) => {
    test.skip(!process.env.LOOK, 'set LOOK to take screenshots')
    await page.setViewportSize({ width, height })
    // With large text the library starts closed, which `start` does not expect.
    await app.start({ 'ui.theme': theme, 'ui.textScale': scale }).catch(() => undefined)
    const tree = page.getByRole('tree', { name: 'Systems and files' })
    const open = async (folder: RegExp, file: RegExp) => {
      if (!(await tree.isVisible())) await page.getByRole('button', { name: 'Library', exact: true }).click()
      await app.row(folder).click()
      await app.row(file).click()
    }
    const shot = (name: string) =>
      page.screenshot({ path: `test-results/look/oscal-${theme}-${width}-${scale}-${name}.png` })
    if (!(await tree.isVisible())) await page.getByRole('button', { name: 'Library', exact: true }).click()
    await app.row('Aster Example Cloud').click()
    await open(/^SSP/, /ssp-2026-10\.json/)
    await page.getByRole('button', { name: 'Use this view for the folder' }).click()
    await expect(page.locator('.tile').first()).toBeVisible()
    await shot('overview')
    for (const tab of ['System', 'People', 'Controls', 'Attachments']) {
      await page.getByRole('tab', { name: tab }).click()
      await page.waitForTimeout(400)
      if (tab === 'Controls' || tab === 'Attachments') {
        await page.locator('tbody tr[aria-rowindex], tbody tr').filter({ hasText: /./ }).first().click()
        await page.waitForTimeout(400)
      }
      await shot(tab.toLowerCase())
      const close = page.getByRole('button', { name: 'Close details' })
      if (width < 1200 && (await close.isVisible())) await close.click()
    }
    if (!(await tree.isVisible())) await page.getByRole('button', { name: 'Library', exact: true }).click()
    // A short window may have scrolled the folder out of the list.
    await page.getByRole('searchbox', { name: 'Filter systems and files' }).fill('poam-2026-10')
    await app.row(/poam-2026-10/).click()
    await page.getByRole('button', { name: 'Use this view for the folder' }).click()
    await page.waitForTimeout(600)
    await shot('poam')
  })
}
