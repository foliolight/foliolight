// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { cpSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { crc32 } from 'node:zlib'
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

/** A ZIP file with the files of a folder, not compressed. Windows has no Python to make one with. */
function zip(folder: string): Buffer {
  const parts: Buffer[] = []
  const list: Buffer[] = []
  let at = 0
  const files = readdirSync(folder, { withFileTypes: true }).filter((f) => f.isFile())
  for (const file of files) {
    const name = Buffer.from(file.name)
    const content = readFileSync(join(folder, file.name))
    // What the entry and the list at the end both say: version, name in
    // UTF-8, method, time, date, checksum, both sizes, lengths of the names.
    const about = Buffer.alloc(26)
    about.writeUInt16LE(20, 0)
    about.writeUInt16LE(0x0800, 2)
    about.writeUInt16LE(0x21, 8)
    about.writeUInt32LE(crc32(content), 10)
    about.writeUInt32LE(content.length, 14)
    about.writeUInt32LE(content.length, 18)
    about.writeUInt16LE(name.length, 22)
    const place = Buffer.alloc(14)
    place.writeUInt32LE(at, 10)
    list.push(Buffer.from('PK\x01\x02\x14\x00', 'latin1'), about, place, name)
    const entry = [Buffer.from('PK\x03\x04', 'latin1'), about, name, content]
    parts.push(...entry)
    at += entry.reduce((sum, part) => sum + part.length, 0)
  }
  const directory = Buffer.concat(list)
  const end = Buffer.alloc(22)
  end.write('PK\x05\x06', 'latin1')
  end.writeUInt16LE(files.length, 8)
  end.writeUInt16LE(files.length, 10)
  end.writeUInt32LE(directory.length, 12)
  end.writeUInt32LE(at, 16)
  return Buffer.concat([...parts, directory, end])
}

/** A library with one system, whose plan came as an archive. */
async function withArchive(app: App, settings: object = {}) {
  const folder = join(app.data, 'packed')
  const plans = join(folder, 'Example System/SSP')
  mkdirSync(plans, { recursive: true })
  const from = join(root, 'fixtures/library/Aster Example Cloud/SSP')
  cpSync(join(from, 'ssp-2026-07.json'), join(plans, 'ssp-2026-07.json'))
  writeFileSync(join(plans, 'package-2026-10.zip'), zip(from))
  await app.start(settings, folder)
}

for (const { theme, size, scale } of looks) {
  test(`an archive opens like a folder (${theme} ${size?.width} ${scale})`, async ({ app, page }) => {
    if (size) await page.setViewportSize(size)
    await withArchive(app, { 'ui.theme': theme, 'ui.textScale': scale })
    const look = (part: string) =>
      process.env.LOOK && page.screenshot({ path: `test-results/look/archive-${theme}-${size?.width}-${scale}-${part}.png` })
    for (const name of ['Example System', 'SSP', 'package-2026-10.zip']) await app.row(name).first().click()
    const zip = app.row(/package-2026-10\.zip/)
    await expect(zip).toHaveAttribute('aria-expanded', 'true')
    await expect(app.row('boundary-diagram.png')).toBeVisible()
    await expect(page.getByText(/^Archive, \d/)).toBeVisible()
    await look('list')
    await app.checkFit()

    await app.row('ssp-undated.json').click()
    await expect(page.getByRole('heading', { level: 1 })).toContainText('ssp-undated.json')
    const hash = page.getByRole('button', { name: /SHA-256/ })
    await expect(hash).toBeVisible()
    await look('document')
    await app.checkFit()
    await app.checkAccessible()
    await hash.click()
    await expect(page.getByText(/in an archive$/)).toBeVisible()
    await look('hash')
    await page.keyboard.press('Escape')

    // Files in an archive are not opened elsewhere from here.
    const tree = page.getByRole('tree', { name: 'Systems and files' })
    if (!(await tree.isVisible())) await page.getByRole('button', { name: 'Library', exact: true }).click()
    // Rows out of sight are not in the page, so go down to it first.
    await tree.press('End')
    await app.row('system-overview.pdf').click()
    await expect(page.getByText('It is inside an archive.')).toBeVisible()
    await expect(page.getByRole('button', { name: 'Open in another application' })).toHaveCount(0)
    await look('attachment')
    await app.checkFit()
    await app.checkAccessible()
  })
}

test('comments and folder settings are not offered in an archive', async ({ app, page }) => {
  await withArchive(app)
  for (const name of ['Example System', 'SSP', 'package-2026-10.zip', 'ssp-undated.json']) await app.row(name).first().click()
  await page.getByRole('tab', { name: /Comments/ }).click()
  await expect(page.getByText('Foliolight never changes an archive', { exact: false })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Add comment' })).toHaveCount(0)
  await page.getByRole('button', { name: 'More actions' }).click()
  await expect(page.getByRole('menuitem', { name: /Show the archive in/ })).toBeVisible()
  await expect(page.getByRole('menuitem', { name: /Set what/ })).toHaveCount(0)
})

test('filtering looks in an archive once it was opened', async ({ app, page }) => {
  await withArchive(app)
  const filter = page.getByRole('searchbox', { name: 'Filter systems and files' })
  await filter.fill('boundary')
  await expect(page.getByText('Nothing here is named "boundary".')).toBeVisible()
  await filter.fill('')
  for (const name of ['Example System', 'SSP', 'package-2026-10.zip']) await app.row(name).first().click()
  await expect(app.row('boundary-diagram.png')).toBeVisible()
  await filter.fill('boundary')
  await expect(app.row('boundary-diagram.png')).toBeVisible()
})
