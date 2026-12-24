// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { test as base, expect, type Page } from '@playwright/test'
import axe from 'axe-core'
import { spawn } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { createInterface } from 'node:readline'

export const root = resolve(import.meta.dirname, '../..')
export const library = join(root, 'fixtures/library')
const program = join(process.env.CARGO_TARGET_DIR ?? join(root, 'target'), 'debug/foliolight-bridge')

export class App {
  constructor(
    readonly page: Page,
    readonly url: string,
    readonly data: string,
  ) {}

  /** Set what the system dialogs answer, and learn what was opened. */
  async host(answers: object = {}): Promise<{ opened: string[]; askedToSave: string[] }> {
    return (await this.page.request.post(`${this.url}host`, { data: answers })).json()
  }

  async call(command: string, args: object = {}): Promise<unknown> {
    return (await this.page.request.post(`${this.url}call/${command}`, { data: args })).json()
  }

  /** Start with a library already added. */
  async start(settings: object = {}, folder = library) {
    await this.host({ folder })
    await this.call('chooseLibrary')
    // One refused setting refuses them all, and pictures would then show the usual look.
    expect(await this.call('changeSettings', settings)).not.toHaveProperty('code')
    await this.page.goto(this.url)
    // With little room the library starts closed.
    const tree = this.page.getByRole('tree', { name: 'Systems and files' })
    const show = this.page.getByRole('button', { name: 'Show the library' })
    await expect(tree.or(show)).toBeVisible()
    if (await show.isVisible()) await show.click()
    await expect(tree).toBeVisible()
  }

  row(name: string | RegExp) {
    return this.page.getByRole('treeitem', { name })
  }

  /** Open a file by clicking down to it. */
  async open(...names: string[]) {
    for (const name of names) await this.row(name).first().click()
    await expect(this.page.getByRole('heading', { level: 1 })).toHaveText(names.at(-1) ?? '')
    // The file is open once its hash button shows.
    if (/\.(json|xml|ya?ml|csv)$/.test(names.at(-1) ?? '')) {
      await expect(this.page.getByRole('button', { name: /SHA-256/ })).toBeVisible()
    }
  }

  /** Nothing scrolls the page sideways or is cut off by its container. */
  async checkFit() {
    const wide = await this.page.evaluate(() => {
      const found: string[] = []
      const page = document.documentElement
      if (page.scrollWidth > page.clientWidth) found.push('page')
      for (const e of document.querySelectorAll<HTMLElement>('button, h1, h2, h3, label, .notice, input, select')) {
        const box = e.getBoundingClientRect()
        if (box.width === 0 || e.closest('.sr-only, .lines')) continue
        // A wide table scrolls inside its own frame, so its headings may be further along.
        const frame = e.closest('.table-scroll')
        if (!frame && (box.right > page.clientWidth + 1 || box.left < -1)) found.push(e.outerHTML.slice(0, 120))
        const cut = e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).textOverflow !== 'ellipsis'
        if (cut && e.tagName === 'BUTTON') found.push(`cut: ${e.outerHTML.slice(0, 120)}`)
      }
      return found
    })
    expect(wide).toEqual([])
  }

  async checkAccessible() {
    // Run through the debugger, since the page's own policy blocks scripts.
    await this.page.evaluate(axe.source)
    const found = await this.page.evaluate(async () => {
      const results = await (window as unknown as { axe: typeof axe }).axe.run()
      return results.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(' | ')}`)
    })
    expect(found).toEqual([])
  }
}

export const test = base.extend<{ app: App }>({
  app: async ({ page }, run) => {
    const data = mkdtempSync(join(tmpdir(), 'foliolight-test-'))
    const bridge = spawn(program, ['--ui', join(root, 'app/dist-bridge'), '--data', data], {
      stdio: ['ignore', 'pipe', 'inherit'],
    })
    const problems: string[] = []
    page.on('pageerror', (error) => problems.push(String(error)))
    page.on('console', (message) => {
      // A refused request is part of many tests and is shown in the window.
      if (message.type() === 'error' && !message.text().includes('422')) problems.push(message.text())
    })
    try {
      const url = await new Promise<string>((found) => {
        createInterface({ input: bridge.stdout }).once('line', found)
      })
      page.on('request', (request) => {
        const to = request.url()
        if (!to.startsWith(url) && !to.startsWith('data:')) problems.push(`request to ${to}`)
      })
      const app = new App(page, url, data)
      // The question about updates has its own test, and is answered in all others.
      await app.call('changeSettings', { 'updates.asked': true })
      await run(app)
      expect(problems).toEqual([])
    } finally {
      bridge.kill()
      rmSync(data, { recursive: true, force: true })
    }
  },
})

export { expect, readFileSync }
