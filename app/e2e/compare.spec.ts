// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { expect, readFileSync, root, test, type App } from './app'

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

interface Report {
  vulnerabilities: Record<string, unknown>[]
}

/** Two months of one report, with one record changed, one added and one gone. */
async function twoReports(app: App, settings: object = {}) {
  const from = join(root, 'fixtures/formats/vulnerability-detail-report/valid.json')
  const report = JSON.parse(readFileSync(from, 'utf8')) as Report
  const folder = join(app.data, 'reports')
  mkdirSync(join(folder, 'Example/Reports'), { recursive: true })
  const write = (name: string) => writeFileSync(join(folder, 'Example/Reports', name), JSON.stringify(report, null, 1))
  const list = report.vulnerabilities
  list[2]!.supplementaryRiskInformation = 'The team applies the fix within 90 days.'
  write('report-2026-08.json')
  list[2]!.supplementaryRiskInformation = 'The team applies the fix within 30 days.'
  list.push({ ...list[0], providerTrackingId: 'NEW-1' })
  list.splice(4, 1)
  write('report-2026-09.json')
  await app.start(settings, folder)
  await app.open('Example', 'Reports', 'report-2026-09.json')
  await app.page.getByRole('button', { name: 'Just this file' }).click()
  await expect(app.page.locator('.tile').first()).toBeVisible()
  return list
}

for (const { theme, size, scale } of looks) {
  test(`two versions side by side (${theme} ${size?.width} ${scale})`, async ({ app, page }) => {
    if (size) await page.setViewportSize(size)
    const list = await twoReports(app, { 'ui.theme': theme, 'ui.textScale': scale })
    const look = (part: string) =>
      process.env.LOOK && page.screenshot({ path: `test-results/look/compare-${theme}-${size?.width}-${scale}-${part}.png` })
    await page.getByRole('button', { name: 'Compare...' }).click()
    const panel = page.getByRole('region', { name: 'Compare files' })
    await expect(panel.getByRole('heading', { name: 'Compare files' })).toBeFocused()
    // The version before this one is chosen without being asked.
    await expect(panel.getByLabel('Compare this file with')).toHaveValue('Example/Reports/report-2026-08.json')
    await expect(panel.getByRole('status')).toHaveText(`3 records differ. ${list.length - 2} records are the same.`)
    await expect(panel.getByRole('button', { name: 'Only in report-2026-08.json: 1' })).toBeVisible()
    await expect(page.locator('#view')).toBeHidden()
    await look('list')
    await panel.getByRole('button', { name: 'Different: 1' }).click()
    const records = panel.getByRole('list', { name: 'Records that differ' }).getByRole('button')
    await expect(records).toHaveCount(1)
    await records.click()
    await expect(panel.locator('.two-sides mark')).toHaveText(['30', '90'])
    await app.checkAccessible()
    await app.checkFit()
    await panel.locator('.compare-record').scrollIntoViewIfNeeded()
    await look('record')

    await panel.getByRole('button', { name: 'Show in outline' }).click()
    await expect(page.getByRole('tab', { name: 'Outline' })).toHaveAttribute('aria-selected', 'true')
    await expect(page.locator('.outline [aria-selected=true], [role=treeitem][aria-selected=true]').last()).toBeVisible()
    await page.getByRole('button', { name: 'Back to the comparison' }).click()
    await expect(panel.getByRole('heading', { name: 'Compare files' })).toBeFocused()
    await expect(panel.locator('.two-sides mark')).toHaveText(['30', '90'])

    await panel.getByLabel('What to compare').selectOption('The rest of the file')
    await expect(panel.getByText('No differences found.')).toBeVisible()
    await panel.getByRole('button', { name: 'Close comparison' }).click()
    await expect(page.getByRole('button', { name: 'Compare...' })).toBeFocused()
    // The outline was opened from here, so it is what shows now.
    await expect(page.locator('.outline')).toBeVisible()
  })
}

test('files without a view, in other formats, or from elsewhere', async ({ app, page }) => {
  const folder = join(app.data, 'mixed')
  mkdirSync(join(folder, 'Example/Notes'), { recursive: true })
  mkdirSync(join(folder, 'Example/Alone'), { recursive: true })
  const write = (name: string, text: string) => writeFileSync(join(folder, 'Example', name), text)
  write('Notes/a.json', '{"owner": "<b>Ann</b>", "days": 5}')
  write('Notes/b.yaml', 'owner: <b>Ben</b>\ndays: 5\n')
  write('Notes/c.xml', '<note>1</note>')
  write('Alone/one.csv', 'ID,Name\n1,x\n2,y\n')
  write('Notes/two.csv', 'ID,Name\n2,z\n1,x\n')
  await app.start({}, folder)
  await app.open('Example', 'Notes', 'a.json')
  await page.getByRole('button', { name: 'Compare...' }).click()
  const panel = page.getByRole('region', { name: 'Compare files' })
  await panel.getByLabel('Compare this file with').selectOption('b.yaml')
  // Text from a file is only ever text.
  await expect(panel.locator('dd')).toHaveText(['<b>Ann</b>', '<b>Ben</b>'])
  await expect(panel.locator('mark')).toHaveText(['Ann', 'Ben'])
  await panel.getByLabel('Compare this file with').selectOption('c.xml')
  await expect(panel.getByText('These two files are in different formats')).toBeVisible()
  await app.checkAccessible()

  await app.open('Alone', 'one.csv')
  await page.getByRole('button', { name: 'Compare...' }).click()
  await expect(panel.getByText('There is no other file in this folder to compare with.')).toBeVisible()
  await app.host({ file: join(folder, 'Example/Notes/two.csv') })
  await panel.getByRole('button', { name: 'Choose another file...' }).click()
  await expect(panel.getByRole('status')).toHaveText('1 record differs. 1 record is the same.')
  await app.checkFit()
})
