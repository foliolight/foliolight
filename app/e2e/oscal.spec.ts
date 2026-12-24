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

test('a control of an open item opens in the plan of the same system', async ({ app, page }) => {
  await app.start()
  await app.row('Aster Example Cloud').click()
  await app.row(/^POAM/).click()
  await app.row(/poam-2026-10\.json/).click()
  await page.getByRole('button', { name: 'Use this view for the folder' }).click()
  await page.getByRole('tab', { name: 'Items' }).click()
  await page.getByRole('row', { name: /POAM-004/ }).click()
  const link = page.getByRole('button', { name: 'IA-2: Open in the system security plan' })
  await expect(link).toBeVisible()
  await app.checkAccessible()
  if (process.env.LOOK) await page.screenshot({ path: 'test-results/look/other-file-link.png' })
  await link.click()
  // The current plan, not an older one, at the control.
  await expect(page.getByRole('heading', { name: 'ssp-2026-10.json' })).toBeVisible()
  await expect(page.getByRole('tab', { name: 'Outline' })).toHaveAttribute('aria-selected', 'true')
  await expect(page.getByRole('main').getByText('/system-security-plan/control-implementation/implemented-requirements/7')).toBeVisible()
  if (process.env.LOOK) await page.screenshot({ path: 'test-results/look/other-file-found.png' })

  // The keyboard is where the link led.
  await expect(page.getByRole('tree', { name: 'Outline' })).toBeFocused()

  // Back at the same page of the same file, with the same record.
  const back = async () => {
    await page.getByRole('button', { name: 'Back' }).click()
    await expect(page.getByRole('heading', { name: 'poam-2026-10.json' })).toBeVisible()
    await expect(page.getByRole('tab', { name: 'Items' })).toHaveAttribute('aria-selected', 'true')
    await expect(page.getByRole('row', { name: /POAM-004/ })).toHaveAttribute('aria-current', 'true')
    await expect(link).toBeVisible()
  }
  await back()
  // The same from the large window, which closes and stays closed.
  await page.getByRole('button', { name: 'Open larger' }).click()
  await page.getByRole('dialog').getByRole('button', { name: 'IA-2: Open in the system security plan' }).click()
  await expect(page.getByRole('heading', { name: 'ssp-2026-10.json' })).toBeVisible()
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await back()
  await expect(page.getByRole('dialog')).toHaveCount(0)
  // A control the plan does not have is named, and the way back is offered.
  await page.getByRole('row', { name: /ZZ-99/ }).click()
  await page.getByRole('button', { name: 'ZZ-99: Open in the system security plan' }).click()
  await expect(page.getByRole('heading', { name: 'ZZ-99 is not in this file' })).toBeVisible()
  await expect(page.getByRole('heading', { name: 'ssp-2026-10.json' })).toBeVisible()
  await app.checkAccessible()
  if (process.env.LOOK) await page.screenshot({ path: 'test-results/look/other-file-missing.png' })
  // However long the name of the item is.
  const title = page.getByRole('heading', { name: 'ZZ-99 is not in this file' })
  await title.evaluate((h) => (h.textContent = `${'/very-long-name'.repeat(20)} is not in this file`))
  await page.setViewportSize({ width: 960, height: 640 })
  await app.checkFit()
  if (process.env.LOOK) await page.screenshot({ path: 'test-results/look/other-file-long.png' })
  await page.setViewportSize({ width: 1440, height: 900 })
  await page.getByRole('button', { name: 'Go back' }).click()
  await expect(page.getByRole('heading', { name: 'poam-2026-10.json' })).toBeVisible()
  await expect(page.getByRole('row', { name: /ZZ-99/ }).getByRole('button')).toBeFocused()
})

test('a link that is answered late does not take anyone away', async ({ app, page }) => {
  await app.start()
  await app.row('Aster Example Cloud').click()
  await app.row(/^POAM/).click()
  await app.row(/poam-2026-10\.json/).click()
  await page.getByRole('button', { name: 'Use this view for the folder' }).click()
  await page.getByRole('tab', { name: 'Items' }).click()
  await page.getByRole('row', { name: /POAM-004/ }).click()
  const gate: { open?: () => void } = {}
  const held = new Promise<void>((done) => {
    gate.open = done
  })
  await page.route('**/*', async (route) => {
    const isIt = route.request().url().includes('otherFile') || route.request().postData()?.includes('otherFile')
    if (isIt) await held
    await route.continue()
  })
  await page.getByRole('button', { name: 'IA-2: Open in the system security plan' }).click()
  await app.row(/^SSP/).click()
  await app.row(/ssp-2026-0/).first().click()
  const heading = page.getByRole('main').getByRole('heading', { level: 1 })
  await expect(heading).not.toHaveText('poam-2026-10.json')
  const opened = await heading.textContent()
  const answered = page.waitForResponse((r) => r.url().includes('otherFile') || !!r.request().postData()?.includes('otherFile'))
  gate.open?.()
  await answered
  await expect(heading).toHaveText(opened ?? '')
  await expect(page.getByText('That did not work')).toHaveCount(0)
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
    await app.start({ 'ui.theme': theme, 'ui.textScale': scale })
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

test('an OSCAL XML file is compared with the XML schema, and a difference leads to its line', async ({ app, page }) => {
  await app.start()
  await app.open('Brightwater Example Hosting', '01 - System Security Plan', 'ssp_v4.xml')
  await page.getByRole('button', { name: /^(Check structure|Structure:)/ }).click()
  await expect(page.getByRole('button', { name: 'Structure: 3 differences' })).toBeAttached()
  const dialog = page.getByRole('dialog', { name: 'Structure check' })
  await expect(dialog).toContainText('The required element "system-information" is missing from "system-characteristics".')
  await expect(dialog).toContainText('http://csrc.nist.gov/ns/oscal/1.0 (version 1.1.3)')
  await app.checkAccessible()
  if (process.env.LOOK) await page.screenshot({ path: 'test-results/look/xml-structure.png' })
  await dialog.getByRole('button', { name: /^Line 26/ }).first().click()
  await expect(page.locator('.line.marked')).toContainText('<system-characteristics>')
})
