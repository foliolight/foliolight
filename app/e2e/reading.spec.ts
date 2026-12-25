// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { cpSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { expect, library, test } from './app'

const SSP = ['Aster Example Cloud', 'SSP', 'ssp-2026-10.json'] as const

test('first run: choose a folder, open a file, read it', async ({ app, page }) => {
  await app.host({ folder: library })
  await page.goto(app.url)
  // On a slow computer the check could come before anything is drawn.
  await expect(page.getByRole('button', { name: 'Choose a folder...' })).toBeVisible()
  await app.checkAccessible()
  await page.getByRole('button', { name: 'Choose a folder...' }).click()
  await app.open('Aster Example Cloud', 'SSP', 'ssp-2026-10.json')
  const outline = page.getByRole('tree', { name: 'Outline' })
  await expect(outline.getByRole('treeitem', { name: /system-security-plan/ })).toBeVisible()
  await expect(page.getByRole('contentinfo')).toContainText(/OSCAL System Security Plan 1\.1\.2/)
  await app.checkAccessible()
  // The library is remembered.
  await page.reload()
  await expect(app.row('Aster Example Cloud')).toBeVisible()
})

test('the outline works from the keyboard', async ({ app, page }) => {
  await app.start()
  await app.open(...SSP)
  const outline = page.getByRole('tree', { name: 'Outline' })
  await expect(outline.getByRole('treeitem', { name: /^metadata/ })).toBeVisible()
  await outline.focus()
  await page.keyboard.press('Home')
  await page.keyboard.press('ArrowRight')
  await page.keyboard.press('ArrowDown')
  await page.keyboard.press('ArrowRight')
  const metadata = outline.getByRole('treeitem', { name: /^metadata/ })
  await expect(metadata).toHaveAttribute('aria-expanded', 'true')
  await expect(metadata).toHaveAttribute('aria-level', '2')
  await expect(metadata).toHaveAttribute('aria-posinset', '2')
  await expect(outline.getByRole('treeitem', { name: /^title/ })).toBeVisible()
  await page.keyboard.press('ArrowRight')
  await expect(page.locator('.path-bar code')).toHaveText('/system-security-plan/metadata/title')
  await expect(page.getByRole('complementary')).toContainText('Aster Example Cloud System Security Plan')
  await page.keyboard.press('ArrowLeft')
  await page.keyboard.press('ArrowLeft')
  await expect(metadata).toHaveAttribute('aria-expanded', 'false')
})

test('find shows each match in the outline and in the source', async ({ app, page }) => {
  await app.start()
  await app.open(...SSP)
  await page.keyboard.press('Control+f')
  const find = page.getByRole('searchbox', { name: 'Find in this file' })
  await expect(find).toBeFocused()
  await find.fill('oscal-version')
  await page.keyboard.press('Enter')
  await expect(page.getByText('1 of 1')).toBeVisible()
  await expect(page.locator('.path-bar code')).toHaveText('/system-security-plan/metadata/oscal-version')
  await page.getByRole('button', { name: 'Show in source' }).click()
  await expect(page.locator('.line.marked')).toContainText('oscal-version')
  await find.fill('not in this file at all')
  await page.keyboard.press('Enter')
  await expect(page.getByText('No matches')).toBeVisible()
  await app.checkAccessible()
})

test('source text matches the file, line by line', async ({ app, page }) => {
  await app.start()
  await app.open(...SSP)
  await page.keyboard.press('Control+g')
  const text = readFileSync(join(library, SSP.join('/')), 'utf8').split('\n')
  await page.getByRole('textbox', { name: 'Go to line' }).fill('400')
  await page.keyboard.press('Enter')
  const marked = page.locator('.line.marked')
  await expect(marked.locator('code')).toHaveText(text[399] ?? '')
  // Rows just outside the view are drawn too, so being there is not enough.
  await expect(marked).toBeInViewport({ ratio: 1 })
  await page.getByRole('textbox', { name: 'Go to line' }).fill('20')
  await page.keyboard.press('Enter')
  await expect(marked.locator('code')).toHaveText(text[19] ?? '')
  await expect(marked).toBeInViewport({ ratio: 1 })
})

test('F5 leaves the panels alone when the library is hidden', async ({ app, page }) => {
  await app.start()
  await app.open(...SSP)
  await expect(page.getByRole('complementary', { name: 'Details' })).toBeVisible()
  await page.getByRole('button', { name: 'Library', exact: true }).click()
  await expect(page.getByRole('tree', { name: 'Library' })).toHaveCount(0)
  await page.keyboard.press('F5')
  await expect(page.getByRole('complementary', { name: 'Details' })).toBeVisible()
})

test('hash check', async ({ app, page }) => {
  await app.start()
  await app.open(...SSP)
  await expect(page.getByRole('button', { name: /SHA-256 ending/ })).toBeVisible()
  await page.keyboard.press('Control+Shift+h')
  const paste = page.getByRole('textbox', { name: /Compare with a hash/ })
  await expect(paste).toBeFocused()
  const list = readFileSync(join(library, 'Aster Example Cloud/SSP/SHA256SUMS'), 'utf8')
  const line = list.split('\n').find((l) => l.includes('ssp-2026-10.json')) ?? ''
  await paste.fill(line.toUpperCase().split(' ')[0] ?? '')
  await expect(page.getByText(/^Match. This file's SHA-256/)).toBeVisible()
  await expect(page.getByText(/^Match. SHA256SUMS in this folder/)).toBeVisible()
  await app.checkAccessible()
  for (const [text, says] of [
    ['0'.repeat(64), /^Does not match/],
    ['a'.repeat(32), /MD5/],
    ['hello', /doesn't look like a hash/],
  ] as const) {
    await paste.fill(text)
    await expect(page.getByText(says)).toBeVisible()
  }
  await page.keyboard.press('Escape')
  await expect(page.getByRole('button', { name: /SHA-256 ending/ })).toBeFocused()
})

test('settings: theme and text size apply at once and are saved', async ({ app, page }) => {
  await app.start()
  await page.getByRole('button', { name: 'Settings' }).click()
  await app.checkAccessible()
  await page.getByRole('radio', { name: 'Dark' }).check()
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
  await page.getByRole('button', { name: 'Larger text' }).click()
  await expect(page.locator('html')).toHaveAttribute('data-text-scale', '110')
  await page.getByRole('button', { name: 'Done' }).click()
  await page.reload()
  await expect(page.locator('html')).toHaveAttribute('data-text-scale', '110')
  const saved = readFileSync(join(app.data, 'config.yaml'), 'utf8')
  expect(saved).toContain('textScale: 110')
})

test('a damaged file and a picture', async ({ app, page }) => {
  const folder = join(app.data, 'packages')
  mkdirSync(join(folder, 'Example/SSP'), { recursive: true })
  writeFileSync(join(folder, 'Example/SSP/broken.json'), '{"a": {"b": "kept"}, "c": [1, 2')
  cpSync(join(library, 'Aster Example Cloud/SSP/boundary-diagram.png'), join(folder, 'Example/SSP/picture.png'))
  await app.start({}, folder)
  await app.open('Example', 'SSP', 'broken.json')
  await expect(page.getByRole('heading', { name: /damaged at line 1/ })).toBeVisible()
  await expect(page.getByRole('tree', { name: 'Outline' })).toContainText('kept')
  await app.row('picture.png').click()
  await expect(page.getByRole('img', { name: 'picture.png' })).toBeVisible()
  await expect(page.getByText(/by \d+ pixels/)).toBeVisible()
  await app.checkAccessible()
})

test('opening elsewhere asks first, and blocks programs', async ({ app, page }) => {
  const folder = join(app.data, 'packages')
  mkdirSync(join(folder, 'Example/SSP'), { recursive: true })
  for (const name of ['notes.pdf', 'setup.exe']) writeFileSync(join(folder, 'Example/SSP', name), 'x')
  await app.start({}, folder)
  await app.open('Example', 'SSP', 'notes.pdf')
  await page.getByRole('button', { name: 'Open in another application' }).click()
  await expect(page.getByRole('dialog')).toContainText('Only open it if you trust')
  await app.checkAccessible()
  expect((await app.host()).opened).toEqual([])
  await page.getByRole('button', { name: 'Open it' }).click()
  await expect(page.getByText('Opened in another application.')).toBeVisible()
  expect((await app.host()).opened).toHaveLength(1)
  await app.row('setup.exe').click()
  await page.getByRole('button', { name: 'Open in another application' }).click()
  await expect(page.getByText(/can run programs/)).toBeVisible()
  expect((await app.host()).opened).toHaveLength(1)
})

test('markup inside files stays text', async ({ app, page }) => {
  const folder = join(app.data, 'packages')
  const attack = '"><img src=x onerror="window.hit=1"><script>window.hit=1</script>\' onfocus=window.hit=1 autofocus x=\''
  mkdirSync(join(folder, 'Example/SSP'), { recursive: true })
  const evil = { [attack]: attack, list: [{ name: attack }], url: 'javascript:window.hit=1' }
  writeFileSync(join(folder, 'Example/SSP/evil.json'), JSON.stringify(evil))
  await app.start({}, folder)
  await app.open('Example', 'SSP', 'evil.json')
  const outline = page.getByRole('tree', { name: 'Outline' })
  await outline.getByRole('treeitem').first().click()
  await expect(page.getByRole('complementary').locator('.value')).toHaveText(attack)
  await page.getByRole('tab', { name: 'Source' }).click()
  await expect(page.locator('.line').first()).toContainText('onerror')
  expect(await page.evaluate(() => 'hit' in window)).toBe(false)
  expect(await page.locator('main img, main script, [onfocus], [onerror]').count()).toBe(0)
})

test('filter, pin and go back', async ({ app, page }) => {
  await app.start()
  await page.keyboard.press('Control+Shift+f')
  await page.keyboard.type('ssp-2026')
  await app.row(/ssp-2026-07/).click({ button: 'right' })
  await page.getByRole('menuitem', { name: 'Pin as the current version' }).click()
  await expect(app.row(/ssp-2026-07.*Pinned/)).toBeVisible()
  await app.row(/ssp-2026-07/).click()
  await app.row('ssp-2026-10.json').first().click()
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('ssp-2026-10.json')
  await page.getByRole('button', { name: 'Back' }).click()
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('ssp-2026-07.json')
})

test('a changed file says so and can be opened again', async ({ app, page }) => {
  const folder = join(app.data, 'packages')
  const file = join(folder, 'Example/SSP/a.json')
  mkdirSync(join(folder, 'Example/SSP'), { recursive: true })
  writeFileSync(file, '{"version": "first"}')
  await app.start({}, folder)
  await app.open('Example', 'SSP', 'a.json')
  await expect(page.getByRole('button', { name: /SHA-256 ending/ })).toBeVisible()
  writeFileSync(file, '{"version": "second one"}')
  await page.getByRole('button', { name: 'Open the new version' }).click({ timeout: 10_000 })
  await expect(page.getByRole('tree', { name: 'Outline' })).toContainText('second one')
})

for (const [width, height] of [
  [960, 640],
  [1440, 900],
] as const) {
  for (const scale of [90, 100, 130, 160]) {
    test(`everything fits at ${width} by ${height}, text ${scale}`, async ({ app, page }) => {
      await page.setViewportSize({ width, height })
      await app.host({ folder: library })
      await app.call('chooseLibrary')
      await app.call('changeSettings', { 'ui.textScale': scale })
      await page.goto(app.url)
      const toggle = page.getByRole('button', { name: 'Library', exact: true })
      await expect(toggle).toBeVisible()
      const show = page.getByRole('button', { name: 'Show the library' })
      const tree = page.getByRole('tree', { name: 'Systems and files' })
      await expect(show.or(tree)).toBeVisible()
      if (await show.isVisible()) await show.click()
      await app.checkFit()
      await app.open(...SSP)
      await expect(page.getByRole('tree', { name: 'Outline' })).toBeVisible()
      await app.checkFit()
      await page.getByRole('button', { name: /SHA-256/ }).click()
      await app.checkFit()
      await page.keyboard.press('Escape')
      await page.getByRole('tab', { name: 'Source' }).click()
      await app.checkFit()
      await page.getByRole('button', { name: 'Settings' }).click()
      await app.checkFit()
    })
  }
}

test('reflows at 400 percent zoom', async ({ app, page }) => {
  await app.host({ folder: library })
  await app.call('chooseLibrary')
  await page.setViewportSize({ width: 360, height: 640 })
  await page.goto(app.url)
  await page.getByRole('button', { name: 'Library', exact: true }).click()
  await app.open(...SSP)
  await expect(page.getByRole('tree', { name: 'Outline' })).toBeVisible()
  await app.checkFit()
})
