// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import type { Page } from '@playwright/test'
import { type App, expect, test } from './app'

const VIEW = {
  apiVersion: 'foliolight/view-schema/v1',
  kind: 'ViewSchema',
  metadata: { id: 'mine/finding', name: 'Finding', version: '1.0.0' },
  datasets: [
    {
      id: 'things',
      label: 'Things',
      source: '/things/*',
      key: 'name',
      fields: { name: { path: 'name' }, state: { path: 'state' } },
    },
  ],
  pages: [
    {
      id: 'about',
      label: 'About',
      sections: [
        { id: 'owner', label: 'Owner', layout: 'fields', source: '/about', fields: [{ path: 'owner' }, { path: 'phone' }] },
        {
          id: 'closed',
          label: 'More',
          layout: 'fields',
          collapsed: true,
          source: '/more',
          fields: [{ path: 'address' }],
        },
      ],
    },
    {
      id: 'things',
      label: 'Things',
      sections: [
        {
          id: 'table',
          label: 'Things',
          layout: 'table',
          dataset: 'things',
          columns: [{ field: 'name' }, { field: 'state' }],
          filters: [{ field: 'state' }],
          detail: { fields: [{ path: 'name' }, { path: 'note' }] },
        },
      ],
    },
    {
      id: 'open',
      label: 'Open only',
      sections: [
        {
          id: 'some',
          label: 'Open things',
          layout: 'table',
          dataset: 'things',
          filter: { field: 'state', equals: 'open' },
          columns: [{ field: 'name' }],
        },
      ],
    },
  ],
}

const number = (i: number) => String(i).padStart(3, '0')

/** A file of 350 things. Every other one is open. */
async function start(app: App, page: Page, view: object = VIEW, settings: object = {}) {
  const things = Array.from({ length: 350 }, (_, i) => ({
    name: `thing-${number(i)}`,
    state: i % 2 ? 'closed' : 'open',
    note: `note-${number(i)}`,
    left: `left-${number(i)}`,
  }))
  const content = {
    about: { owner: 'Ada Example', phone: '555-0100', fax: '555-0199' },
    more: { address: '1 Example Street' },
    other: { word: 'unlisted' },
    things,
  }
  const folder = join(app.data, 'packages', 'Example')
  mkdirSync(folder, { recursive: true })
  writeFileSync(join(folder, 'a.json'), JSON.stringify(content, null, 1))
  mkdirSync(join(app.data, 'views'), { recursive: true })
  writeFileSync(join(app.data, 'views', 'finding.view.yaml'), JSON.stringify(view))
  await app.start(settings, join(app.data, 'packages'))
  await app.open('Example', 'a.json')
  await page.getByRole('combobox', { name: 'View' }).selectOption('Finding')
  await expect(page.locator('.page')).toBeVisible()
}

async function find(page: Page, text: string) {
  await page.getByRole('searchbox', { name: 'Find in this file' }).fill(text)
  await page.keyboard.press('Enter')
  await expect(page.getByText(/^1 of /)).toBeVisible()
}

const pageTab = (page: Page, name: string) => page.getByRole('tab', { name, exact: true })
const isOn = (page: Page, name: string) => expect(pageTab(page, name)).toHaveAttribute('aria-selected', 'true')
const row = (page: Page) => page.locator('.data-table tr[aria-current]')

test('a match in a field is shown in the document', async ({ app, page }) => {
  await start(app, page)
  await find(page, '555-0100')
  await isOn(page, 'Document')
  await isOn(page, 'About')
  await expect(page.locator('[data-found]')).toHaveText(/555-0100/)
  await expect(page.locator('[data-found]')).toBeInViewport()
  await expect(page.locator('.seek-notice .notice')).toHaveCount(0)
  // Find keeps the keyboard, for the next match.
  await expect(page.getByRole('searchbox', { name: 'Find in this file' })).toBeFocused()
  await app.checkAccessible()
  // A part that is closed opens.
  await find(page, '1 Example Street')
  await expect(page.locator('[data-found]')).toBeInViewport()
})

test('a match beyond the first rows of a table on another page is shown', async ({ app, page }) => {
  await start(app, page)
  await find(page, 'thing-250')
  await isOn(page, 'Things')
  await expect(row(page)).toHaveText(/thing-250/)
  await expect(row(page)).toBeInViewport()
  await expect(page.getByText('Showing 201 to 300 of 350')).toBeVisible()
  await app.checkAccessible()
  await page.getByRole('button', { name: 'Show earlier' }).click()
  await expect(page.getByText('Showing 101 to 300 of 350')).toBeVisible()
  await expect(page.locator('.row-button').first()).toHaveText('thing-100')
  await page.getByRole('button', { name: 'Load more' }).click()
  await expect(page.getByText('Showing 101 to 350 of 350')).toBeVisible()
  await page.getByRole('button', { name: 'Go to the first' }).click()
  await expect(page.getByText('Showing 1 to 100 of 350')).toBeVisible()
  // The order of the table counts, and not that of the file.
  await page.getByRole('button', { name: 'Name', exact: true }).click()
  await page.getByRole('button', { name: 'Name', exact: true }).click()
  await expect(page.locator('.row-button').first()).toHaveText('thing-349')
  await find(page, 'thing-010')
  await expect(row(page)).toHaveText(/thing-010/)
  await expect(page.getByText('Showing 301 to 350 of 350')).toBeVisible()
})

test('a match in the details of a record opens them', async ({ app, page }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await start(app, page)
  await find(page, 'note-120')
  await expect(row(page)).toHaveText(/thing-120/)
  await expect(page.locator('.details [data-found]')).toHaveText(/note-120/)
  await app.checkAccessible()
})

test('in a small window the details are offered and do not cover the view', async ({ app, page }) => {
  await page.setViewportSize({ width: 960, height: 640 })
  await start(app, page)
  await find(page, 'note-120')
  await expect(row(page)).toBeInViewport()
  await expect(page.locator('.details')).toHaveCount(0)
  await page.getByRole('button', { name: 'Show details' }).click()
  await expect(page.locator('.details [data-found]')).toHaveText(/note-120/)
})

test('a match in a record that a filter hides is offered', async ({ app, page }) => {
  await start(app, page)
  await pageTab(page, 'Things').click()
  await page.getByRole('button', { name: 'Filters' }).click()
  await page.getByLabel('State', { exact: true }).selectOption({ label: 'open (175)' })
  await page.getByRole('searchbox', { name: 'Search things' }).fill('thing-0')
  await expect(page.locator('.table-count')).toHaveText('50 of 350 records')
  // No other table of the view lists it.
  await find(page, '"thing-201"')
  const notice = page.getByRole('region', { name: 'The match is in a record this table leaves out' })
  await expect(notice).toBeVisible()
  // Nothing has moved, and the filters are as they were.
  await expect(page.locator('.table-count')).toHaveText('50 of 350 records')
  await app.checkAccessible()
  await notice.getByRole('button', { name: 'Show this record' }).click()
  await expect(row(page)).toHaveText(/thing-201/)
  await expect(row(page).getByRole('button')).toBeFocused()
  await expect(page.locator('.table-count')).toHaveText('350 records')
  await expect(page.getByRole('searchbox', { name: 'Search things' })).toHaveValue('')
  await expect(notice).toHaveCount(0)
})

test("a match in a record that the table's own filter hides is offered", async ({ app, page }) => {
  await start(app, page, { ...VIEW, pages: VIEW.pages.filter((p) => p.id !== 'things') })
  await find(page, 'thing-201')
  await isOn(page, 'Open only')
  await page.getByRole('button', { name: 'Show this record' }).click()
  await expect(row(page)).toHaveText(/thing-201/)
  await page.getByRole('button', { name: 'Restore the table filter' }).click()
  await expect(page.locator('.table-count')).toHaveText('175 of 350 records')
})

test('a match the view does not show is offered in the outline', async ({ app, page }) => {
  await start(app, page)
  const notice = page.getByRole('region', { name: 'This view does not show this match' })
  // In a record, whose row is marked.
  await find(page, 'left-150')
  await expect(notice).toBeVisible()
  await expect(row(page)).toHaveText(/thing-150/)
  // In a part of the file no section reads.
  await find(page, 'unlisted')
  await expect(notice).toBeVisible()
  await isOn(page, 'Document')
  await app.checkAccessible()
  await notice.getByRole('button', { name: 'Show in outline' }).click()
  await isOn(page, 'Outline')
  await expect(page.locator('.outline [aria-selected=true]')).toHaveText(/unlisted/)
  await expect(page.getByRole('tree', { name: /./ }).last()).toBeFocused()
  // Going back does not bring the notice back.
  await pageTab(page, 'Document').click()
  await expect(notice).toHaveCount(0)
})

test('the details follow the search, and then let go of it', async ({ app, page }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await start(app, page)
  // A match in the details shows them, also to someone on another tab.
  await find(page, 'thing-120')
  await page.getByRole('tab', { name: /^Comments/ }).click()
  await find(page, 'note-120')
  await expect(page.locator('.details [data-found]')).toBeVisible()
  await find(page, '555-0100')
  await expect(page.locator('.details [data-found]')).toHaveCount(0)
  // The keyboard goes back to the search when a notice is closed.
  await find(page, 'unlisted')
  await page.locator('.seek-notice').getByRole('button', { name: 'Dismiss' }).press('Enter')
  await expect(page.getByRole('searchbox', { name: 'Find in this file' })).toBeFocused()
})

const looks = process.env.LOOK ? ['light', 'dark'] : ['light']
for (const theme of looks) {
  for (const [width, height] of [
    [960, 640],
    [1440, 900],
  ] as const) {
    for (const scale of [100, 160]) {
      test(`what a search shows fits (${theme} ${width} ${scale})`, async ({ app, page }) => {
        const look = (part: string) =>
          process.env.LOOK && page.screenshot({ path: `test-results/look/find-${theme}-${width}-${scale}-${part}.png` })
        await page.setViewportSize({ width, height })
        await start(app, page, VIEW, { 'ui.theme': theme, 'ui.textScale': scale })
        const steps = { field: '555-0100', row: 'thing-250', details: 'note-120', absent: 'left-150' }
        for (const [part, text] of Object.entries(steps)) {
          await find(page, text)
          const shown = page.locator(part === 'field' ? '[data-found]' : '.data-table tr[aria-current]')
          const notice = page.locator('.seek-notice h2')
          const said = part === 'absent' || (part === 'details' && !(width === 1440 && scale === 100))
          await expect(shown).toBeVisible()
          await expect(notice).toHaveCount(said ? 1 : 0)
          // What is said comes first. With large text or in a small window there is not room for all of it.
          if (said) await expect(notice).toBeInViewport()
          if (!said || (width === 1440 && scale === 100)) await expect(shown).toBeInViewport()
          if (scale === 100) await expect(page.getByRole('searchbox', { name: 'Find in this file' })).toBeInViewport()
          await look(part)
          await app.checkFit()
        }
        await app.checkAccessible()
      })
    }
  }
}
