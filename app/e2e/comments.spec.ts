// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { chmodSync, cpSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import type { Locator, Page } from '@playwright/test'
import { expect, library, root, test, type App } from './app'

const SYSTEM = 'Cobalt Example Systems'
const V1 = 'poam-v1-2026-07.yaml'
const V2 = 'poam-v2-2026-08.yaml'

/** A library that can be written to, and where its comments go. */
function copy(app: App): { folder: string; poam: string; file: string } {
  const folder = join(app.data, 'packages')
  const poam = join(folder, SYSTEM, 'POAM')
  mkdirSync(poam, { recursive: true })
  for (const name of [V1, V2]) cpSync(join(library, SYSTEM, 'POAM', name), join(poam, name))
  const reports = join(folder, SYSTEM, 'VulnReports')
  mkdirSync(reports)
  cpSync(join(root, 'fixtures/formats/vulnerability-detail-report/valid.json'), join(reports, 'report.json'))
  return { folder, poam, file: join(poam, '.foliolight-comments.yaml') }
}

const panel = (page: Page) => page.getByRole('complementary', { name: 'Details and comments' })

async function item(page: Page, number: number) {
  const outline = page.getByRole('tree', { name: 'Outline' })
  // Rows out of view are not drawn, so begin from the top with all closed.
  await page.getByRole('button', { name: 'Collapse all' }).click()
  await outline.focus()
  await page.keyboard.press('Home')
  const list = outline.getByRole('treeitem', { name: /poam-items/ })
  if (!(await list.isVisible())) await page.keyboard.press('ArrowRight')
  await list.click()
  await outline.locator('[aria-level="3"]').getByText(String(number), { exact: true }).click()
}

async function write(page: Page, text: string): Promise<Locator> {
  const form = panel(page).getByRole('form', { name: 'New comment' })
  await form.getByRole('textbox', { name: 'Comment', exact: true }).fill(text)
  return form
}

test('comments are made, followed to the next version, and settled', async ({ app, page }) => {
  const { folder, file } = copy(app)
  await app.start({}, folder)
  await app.open(SYSTEM, 'POAM', V1)
  await item(page, 1)
  await page.keyboard.press('ControlOrMeta+Alt+m')
  // The first time, who can read comments comes first.
  const notice = page.getByRole('dialog', { name: 'Before your first comment here' })
  await expect(notice.getByText('Anyone who can read the folder can read the comments.')).toBeVisible()
  await app.checkAccessible()
  await notice.getByRole('button', { name: 'Continue' }).click()
  const form = await write(page, 'Is the **date** right?')
  await form.getByRole('textbox', { name: 'Your name' }).fill('R. Reviewer')
  await form.getByRole('combobox', { name: 'Severity' }).selectOption('High')
  await form.getByRole('textbox', { name: 'Tags' }).fill('dates, dates')
  await app.checkAccessible()
  await app.checkFit()
  expect(existsSync(file)).toBe(false)
  await form.getByRole('button', { name: 'Save comment' }).click()
  await expect(panel(page).getByText('R. Reviewer')).toBeVisible()
  await expect(panel(page).getByRole('button', { name: 'Add comment' })).toBeFocused()
  await expect(panel(page).getByRole('tab', { name: 'Comments (1)' })).toBeVisible()
  await expect(page.getByRole('contentinfo').getByText('1 comment')).toBeVisible()
  await expect(page.getByRole('treeitem', { name: /1 comment/ })).toBeVisible()
  expect(readFileSync(file, 'utf8')).toContain('kind: oscal-uuid')

  // Not asked again, and the name is known.
  for (const n of [2, 3, 4, 5, 6]) {
    await item(page, n)
    await panel(page).getByRole('button', { name: 'Add comment' }).click()
    const next = await write(page, `Note ${n}`)
    await expect(next.getByRole('textbox', { name: 'Your name' })).toHaveCount(0)
    await page.keyboard.press('ControlOrMeta+Enter')
    await expect(panel(page).getByRole('tab', { name: `Comments (${n})` })).toBeVisible()
  }

  await app.row(V2).click()
  await expect(page.getByRole('contentinfo').getByText(/6 comments \(\d changed, \d not found\)/)).toBeVisible()
  await expect(panel(page).getByRole('heading', { name: 'Not found in this version' })).toBeVisible()
  await app.checkAccessible()
  await app.checkFit()
  const changed = panel(page).getByRole('article').filter({ hasText: 'The content changed' })
  const before = await changed.count()
  expect(before).toBeGreaterThan(0)
  await changed.first().getByRole('button', { name: /^Still applies/ }).click()
  await expect(changed).toHaveCount(before - 1)

  // One that is gone goes to another item.
  const lost = panel(page).getByRole('article').filter({ hasText: 'This is not in the open version' })
  const gone = await lost.count()
  await lost.first().getByRole('button', { name: /^Attach elsewhere/ }).click()
  await item(page, 1)
  await expect(panel(page).getByText('Selected now: item 1')).toBeVisible()
  await panel(page).getByRole('button', { name: 'Attach here' }).click()
  await expect(lost).toHaveCount(gone - 1)

  const any = panel(page).getByRole('article').filter({ hasText: 'Note' }).first()
  await any.getByRole('button', { name: /^Resolve/ }).click()
  await panel(page).getByRole('combobox', { name: 'Show comments that are' }).selectOption('Resolved')
  await expect(panel(page).getByRole('article')).toHaveCount(1)
  await panel(page).getByRole('button', { name: /^Delete/ }).click()
  await page.getByRole('dialog').getByRole('button', { name: 'Delete' }).click()
  await expect(panel(page).getByText('No comments with this status.')).toBeVisible()
  await expect(panel(page).getByRole('tab', { name: 'Comments (5)' })).toBeVisible()
})

test('what is being written is kept, and two people do not overwrite each other', async ({ app, page }) => {
  const { folder, file } = copy(app)
  await app.start({ 'comments.author': 'A', 'comments.noticed': ['packages'] }, folder)
  await app.open(SYSTEM, 'POAM', V1)
  await panel(page).getByRole('tab', { name: 'Comments' }).click()
  await panel(page).getByRole('button', { name: 'Add comment' }).click()
  await write(page, 'Half a thought')
  await app.row(V2).click()
  await expect(panel(page).getByRole('button', { name: 'Add comment' })).toBeVisible()
  await app.row(V1).click()
  const kept = panel(page).getByRole('textbox', { name: 'Comment', exact: true })
  await expect(kept).toHaveValue('Half a thought')
  await panel(page).getByRole('button', { name: 'Save comment' }).click()
  const card = panel(page).getByRole('article')
  await expect(card).toContainText('Half a thought')

  await card.getByRole('button', { name: /^Edit/ }).click()
  const text = readFileSync(file, 'utf8')
  const theirs = text.replace('Half a thought', 'Their words').replace(/updated: .*/, 'updated: "2031-01-01T00:00:00Z"')
  expect(theirs).not.toBe(text)
  writeFileSync(file, theirs)
  await panel(page).getByRole('textbox', { name: 'Comment', exact: true }).fill('My words')
  await panel(page).getByRole('button', { name: 'Save comment' }).click()
  await expect(panel(page).getByRole('heading', { name: 'Someone else changed this comment' })).toBeVisible()
  await expect(panel(page).getByRole('blockquote')).toHaveText('Their words')
  await panel(page).getByRole('button', { name: 'Keep mine' }).click()
  await expect(card).toContainText('My words')
  expect(readFileSync(file, 'utf8')).not.toContain('Their words')
})

test('a folder that cannot be written to says so', async ({ app, page }) => {
  test.skip(process.platform === 'win32', 'chmod does not lock a folder on Windows')
  const { folder, poam } = copy(app)
  await app.start({}, folder)
  await app.open(SYSTEM, 'POAM', V1)
  await panel(page).getByRole('tab', { name: 'Comments' }).click()
  chmodSync(poam, 0o555)
  try {
    await panel(page).getByRole('button', { name: 'Add comment' }).click()
    await expect(panel(page).getByRole('heading', { name: 'Comments are turned off for this folder' })).toBeVisible()
    await expect(panel(page).getByText('Foliolight does not have permission to write in this folder.')).toBeVisible()
    await app.checkAccessible()
  } finally {
    chmodSync(poam, 0o755)
  }
  await panel(page).getByRole('button', { name: 'Try again' }).click()
  await expect(page.getByRole('dialog', { name: 'Before your first comment here' })).toBeVisible()
  expect(readdirSync(poam)).toEqual([V1, V2])
})

test('a record in a table gets a comment, and comments are exported', async ({ app, page }) => {
  const { folder } = copy(app)
  await app.start({ 'comments.author': 'A', 'comments.noticed': ['packages'] }, folder)
  await app.open(SYSTEM, 'VulnReports', 'report.json')
  await page.getByRole('button', { name: 'Just this file' }).click()
  await page.locator('.tile').first().click()
  await page.locator('.row-button').first().click()
  const title = await panel(page).getByRole('heading', { level: 3 }).textContent()
  await page.keyboard.press('ControlOrMeta+Alt+m')
  const form = await write(page, '=1+1 is a formula')
  await expect(form.getByRole('radio', { name: title ?? '' })).toBeChecked()
  await form.getByRole('button', { name: 'Save comment' }).click()
  await expect(panel(page).getByRole('heading', { name: `On ${title}` })).toBeVisible()
  await panel(page).getByRole('button', { name: 'Go to' }).click()
  await expect(page.getByRole('tab', { name: 'Outline' })).toHaveAttribute('aria-selected', 'true')

  const save = join(app.data, 'comments.csv')
  await app.host({ save })
  await panel(page).getByRole('button', { name: 'Export…' }).click()
  await page.getByRole('radio', { name: /csv/ }).check()
  await page.getByRole('radio', { name: 'The whole library' }).check()
  await app.checkAccessible()
  await page.getByRole('button', { name: 'Choose where to save...' }).click()
  await expect(page.getByText('Saved 1 comment.')).toBeVisible()
  expect(readFileSync(save, 'utf8')).toContain("'=1+1 is a formula")
})

for (const [width, height, scale, theme] of [
  [1440, 900, 100, 'light'],
  [960, 640, 100, 'dark'],
  [960, 640, 160, 'light'],
] as const) {
  test(`a record opens in a large window with its comments (${width} ${scale} ${theme})`, async ({ app, page }) => {
    await page.setViewportSize({ width, height })
    const { folder } = copy(app)
    await app.start({ 'comments.author': 'A', 'ui.theme': theme, 'ui.textScale': scale }, folder)
    const tree = page.getByRole('tree', { name: 'Systems and files' })
    if (!(await tree.isVisible())) await page.getByRole('button', { name: 'Library', exact: true }).click()
    await app.open(SYSTEM, 'VulnReports', 'report.json')
    await page.getByRole('button', { name: 'Just this file' }).click()
    await page.locator('.tile').first().click()
    await page.locator('.row-button').first().click()
    const title = (await panel(page).getByRole('heading', { level: 3 }).textContent()) ?? ''
    // What is being written goes along, and is never in two places.
    await panel(page).getByRole('tab', { name: 'Comments' }).click()
    await panel(page).getByRole('button', { name: 'Add comment' }).click()
    await page.getByRole('button', { name: 'Continue' }).click()
    await write(page, 'Begun beside the table')
    await panel(page).getByRole('tab', { name: 'Details' }).click()
    await panel(page).getByRole('button', { name: 'Open larger' }).click()
    const large = page.getByRole('dialog', { name: title })
    await expect(large.locator('.field-list')).toBeVisible()
    await expect(page.getByRole('form', { includeHidden: true })).toHaveCount(1)
    const text = large.getByRole('textbox', { name: 'Comment', exact: true })
    await expect(text).toHaveValue('Begun beside the table')
    await text.fill('Written below the record')
    await app.checkAccessible()
    await app.checkFit()
    if (process.env.LOOK) await page.screenshot({ path: `test-results/look/record-${width}-${scale}-form.png` })
    await large.getByRole('button', { name: 'Save comment' }).click()
    await expect(large.getByText('Written below the record')).toBeVisible()
    await expect(large.getByRole('button', { name: 'Add comment' })).toBeFocused()

    // A second one, without leaving. A question asked on top closes alone.
    await large.getByRole('button', { name: 'Add comment' }).click()
    await text.fill('And another')
    await large.getByRole('button', { name: 'Save comment' }).click()
    await expect(large.getByRole('article')).toHaveCount(2)
    await large.getByRole('button', { name: /^Delete/ }).first().click()
    await expect(page.getByRole('dialog', { name: 'Delete this comment?' })).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(page.getByRole('dialog', { name: 'Delete this comment?' })).toHaveCount(0)
    await expect(large).toBeVisible()
    await app.checkAccessible()
    if (process.env.LOOK) await page.screenshot({ path: `test-results/look/record-${width}-${scale}-comments.png` })

    await page.keyboard.press('Escape')
    await expect(large).toHaveCount(0)
    await expect(panel(page).getByRole('button', { name: 'Open larger' })).toBeFocused()
    await expect(panel(page).getByRole('tab', { name: 'Comments (2)' })).toBeVisible()
    await panel(page).getByRole('button', { name: 'Open larger' }).click()
    await large.getByRole('button', { name: 'Show in outline' }).click()
    await expect(large).toHaveCount(0)
    await expect(page.getByRole('tab', { name: 'Outline' })).toHaveAttribute('aria-selected', 'true')
  })
}

test('writing in the large window loses nothing', async ({ app, page }) => {
  const { folder } = copy(app)
  // One long record with an address, so that the window has to scroll inside.
  const change = {
    changeType: 'Adaptive',
    changeDescription: 'An example change',
    impactAnalysis: 'A long example text. '.repeat(900),
    certificationPackageOverviewUri: 'https://example.com/overview.json',
  }
  const other = { ...change, changeDescription: 'Another example change' }
  writeFileSync(join(folder, SYSTEM, 'VulnReports', 'changes.json'), JSON.stringify({ notifications: [change, other] }))
  await app.start({ 'comments.noticed': ['packages'] }, folder)
  await app.open(SYSTEM, 'VulnReports', 'changes.json')
  await page.getByRole('button', { name: 'Just this file' }).click()
  await page.getByRole('button', { name: 'An example change' }).click()
  await panel(page).getByRole('button', { name: 'Open larger' }).click()
  const large = page.getByRole('dialog', { name: 'An example change' })
  await expect(large.getByText('https://example.com/overview.json')).toBeAttached()
  const over = () => large.evaluate((d) => [d, d.querySelector('.dialog-body')].map((e) => e && e.scrollHeight - e.clientHeight))
  expect(await over()).toEqual([0, 0])

  await page.keyboard.press('ControlOrMeta+Alt+m')
  const text = large.getByRole('textbox', { name: 'Comment', exact: true })
  await text.fill('About all of it')
  await large.getByRole('textbox', { name: 'Your name' }).fill('Example Writer')
  // Loading the page again would lose it.
  await page.keyboard.press('F5')
  await page.keyboard.press('ControlOrMeta+r')
  await expect(text).toHaveValue('About all of it')
  await page.keyboard.press('Escape')
  await panel(page).getByRole('button', { name: 'Open larger' }).click()
  await expect(text).toHaveValue('About all of it')
  await expect(large.getByRole('textbox', { name: 'Your name' })).toHaveValue('Example Writer')

  // It is not about this record, so the list goes to where it is.
  await large.getByRole('radio', { name: 'The whole document' }).check()
  await large.getByRole('button', { name: 'Save comment' }).click()
  const scope = (name: string) => page.getByRole('group', { name: 'Show comments on' }).getByRole('button', { name })
  await expect(scope('Whole document (1)')).toHaveAttribute('aria-pressed', 'true')
  await expect(large.getByRole('article')).toContainText('About all of it')

  // One on the record. Each choice lists its own, and All lists both.
  await scope('This record (0)').click()
  await expect(large.getByText('No comments on this record yet.')).toBeVisible()
  await large.getByRole('button', { name: 'Add comment' }).click()
  await expect(large.getByRole('radio', { name: 'An example change' })).toBeChecked()
  await text.fill('About one of them')
  await large.getByRole('button', { name: 'Save comment' }).click()
  await expect(large.getByRole('article')).toHaveCount(1)
  await expect(large.getByRole('article')).toContainText('About one of them')
  await scope('All (2)').click()
  await expect(large.getByRole('article')).toHaveCount(2)
  await app.checkAccessible()
  await app.checkFit()
  if (process.env.LOOK) await page.screenshot({ path: 'test-results/look/scope-large.png' })
  await scope('Whole document (1)').click()
  await expect(large.getByRole('article')).toHaveCount(1)
  await expect(large.getByRole('article')).toContainText('About all of it')
  // Beginning one from that list is about the whole document.
  await large.getByRole('button', { name: 'Add comment' }).click()
  await expect(large.getByRole('radio', { name: 'The whole document' })).toBeChecked()
  await large.getByRole('button', { name: 'Cancel' }).click()
  await page.keyboard.press('Escape')

  // Another record does not open the window by itself, and a filter is kept.
  await page.getByRole('button', { name: 'Another example change' }).click()
  await expect(panel(page).getByRole('heading', { name: 'Another example change' })).toBeVisible()
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await panel(page).getByRole('tab', { name: 'Comments (2)' }).click()
  await scope('This record (0)').click()
  await expect(panel(page).getByRole('article')).toHaveCount(0)
  await scope('All (2)').click()
  await expect(panel(page).getByRole('article')).toHaveCount(2)
  await app.checkAccessible()
  if (process.env.LOOK) await page.screenshot({ path: 'test-results/look/scope-side.png' })
  await panel(page).getByRole('combobox', { name: 'Show comments that are' }).selectOption('resolved')
  await panel(page).getByRole('tab', { name: 'Details' }).click()
  await panel(page).getByRole('button', { name: 'Open larger' }).click()
  // The same choices in the window, with the numbers they lead to.
  await expect(scope('All (0)')).toHaveAttribute('aria-pressed', 'true')
  await expect(page.getByRole('dialog').getByText('No comments with this status.')).toBeVisible()
  await page.keyboard.press('Escape')
  await panel(page).getByRole('tab', { name: 'Comments (2)' }).click()
  await expect(panel(page).getByRole('combobox', { name: 'Show comments that are' })).toHaveValue('resolved')
})

test('the choice of comments holds while records change, and a lost one finds its place', async ({ app, page }) => {
  const { folder } = copy(app)
  const changes = (...names: string[]) =>
    writeFileSync(
      join(folder, SYSTEM, 'VulnReports', 'changes.json'),
      JSON.stringify({ notifications: names.map((changeDescription) => ({ changeType: 'Adaptive', changeDescription })) }),
    )
  changes('First example', 'Second example', 'Third example')
  await app.start({ 'comments.noticed': ['packages'], 'comments.author': 'A' }, folder)
  await app.open(SYSTEM, 'VulnReports', 'changes.json')
  await page.getByRole('button', { name: 'Just this file' }).click()
  await page.getByRole('button', { name: 'Third example' }).click()
  await panel(page).getByRole('tab', { name: 'Comments' }).click()
  const scope = (name: string | RegExp) =>
    page.getByRole('group', { name: 'Show comments on' }).getByRole('button', { name })
  const status = panel(page).getByRole('combobox', { name: 'Show comments that are' })

  // A new comment is listed, whatever status was asked for.
  await status.selectOption('resolved')
  await panel(page).getByRole('button', { name: 'Add comment' }).click()
  await (await write(page, 'On the third')).getByRole('button', { name: 'Save comment' }).click()
  await expect(panel(page).getByRole('article')).toContainText('On the third')
  await expect(status).toHaveValue('all')

  // While the next record is read, the list does not turn to all comments.
  const gate: (() => void)[] = []
  const held = new Promise<void>((resolve) => void gate.push(resolve))
  await page.route('**/call/record', async (route) => {
    await held
    await route.continue()
  })
  await page.getByRole('button', { name: 'First example' }).click()
  await expect(panel(page).getByText('Reading...').and(page.locator(':visible'))).toBeVisible()
  await expect(scope('This record')).toHaveAttribute('aria-pressed', 'true')
  await expect(panel(page).getByRole('article')).toHaveCount(0)
  gate[0]?.()
  await expect(scope('This record (0)')).toHaveAttribute('aria-pressed', 'true')

  // The third record goes, and its comment is only among all.
  changes('First example', 'Second example')
  await app.open('report.json')
  await app.open('changes.json')
  await page.getByRole('button', { name: 'Just this file' }).click()
  await page.getByRole('button', { name: 'First example' }).click()
  await panel(page).getByRole('tab', { name: 'Details' }).click()
  await panel(page).getByRole('button', { name: 'Open larger' }).click()
  const large = page.getByRole('dialog', { name: 'First example' })
  await expect(large.getByRole('article')).toHaveCount(0)
  await scope('All (1)').click()
  await large.getByRole('button', { name: /^Attach elsewhere/ }).click()
  await expect(large.getByText('close this window and select it')).toBeVisible()
  await app.checkAccessible()
  await page.keyboard.press('Escape')
  // The question goes along to the side panel, where another row can be chosen.
  await expect(panel(page).getByRole('tab', { name: 'Comments (1)' })).toBeFocused()
  await page.getByRole('button', { name: 'Second example' }).click()
  await expect(panel(page).getByText('Selected now: Second example')).toBeVisible()
  await panel(page).getByRole('button', { name: 'Attach here' }).click()
  await expect(scope('This record (1)')).toBeVisible()
})

test('while the comments of a file are read, those of the last file are gone', async ({ app, page }) => {
  const { folder } = copy(app)
  await app.start({}, folder)
  await app.open(SYSTEM, 'POAM', V1)
  const add = page.getByRole('button', { name: 'Add comment' })
  await panel(page).getByRole('tab', { name: 'Comments' }).click()
  await expect(add).toBeVisible()
  const gate: (() => void)[] = []
  const held = new Promise<void>((resolve) => void gate.push(resolve))
  await page.route('**/call/comments', async (route) => {
    await held
    await route.continue()
  })
  await app.row(new RegExp(V2)).click()
  await expect(page.getByRole('heading', { name: V2 })).toBeVisible()
  await expect(panel(page).getByText('Reading...')).toBeVisible()
  await expect(add).toBeHidden()
  // Nor does the key start one on what is not known yet.
  await page.keyboard.press('ControlOrMeta+Alt+m')
  await expect(page.getByRole('dialog')).toBeHidden()
  gate[0]?.()
  await expect(add).toBeVisible()
})
