// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { call } from './api'
import type { Node, Step } from './types'

const PAGE = 200

interface Branch {
  place: string
  address: string
  node: Node
  /** How many children, or null while that is not known. */
  count: number | null
  items: Map<number, Node>
  /** Children read from the start with none missing. */
  read: number
  /** One past the last child seen, which a search can put far ahead. */
  seen: number
  open: Map<number, Branch>
  loading: Set<number>
}

export interface OutlineRow {
  /** Positions from the top, such as 0.12.3. Names can repeat, these cannot. */
  place: string
  address: string
  level: number
  index: number
  siblings: number | null
  /** Missing until its page arrives. */
  node: Node | null
  branch: Branch | null
}

const join = (place: string, index: number) => (place === '' ? `${index}` : `${place}.${index}`)

export function canOpen(node: Node): boolean {
  if (node.kind === 'object' || node.kind === 'list') return node.children !== 0
  return node.kind === 'element' && node.children !== 0 && node.preview === null
}

/**
 * The outline of one open document. It holds only what has been looked at:
 * a list of a million items costs nothing until its rows come into view.
 */
export class Outline {
  private root: Branch | null = null
  private listeners = new Set<() => void>()
  private stale = false
  /** Changes whenever the rows do. */
  version = 0

  constructor(private session: number) {}

  subscribe = (listener: () => void) => {
    this.listeners.add(listener)
    return () => {
      this.listeners.delete(listener)
    }
  }

  snapshot = () => this.version

  close() {
    this.stale = true
  }

  private changed() {
    this.version += 1
    for (const listener of this.listeners) listener()
  }

  private branch(place: string, address: string, node: Node): Branch {
    const count = node.children
    const empty = { items: new Map(), open: new Map(), loading: new Set<number>(), read: 0, seen: 0 }
    return { place, address, node, count, ...empty }
  }

  private keep(branch: Branch, index: number, node: Node) {
    branch.items.set(index, node)
    branch.seen = Math.max(branch.seen, index + 1)
    while (branch.items.has(branch.read)) branch.read += 1
  }

  /** Start with the document's own contents showing. */
  async start(): Promise<void> {
    const node = await call<Node>('root', { session: this.session })
    if (this.stale) return
    if (node.kind === 'element') {
      // An XML document has one main element, shown as the first row.
      this.root = this.branch('', '', { ...node, children: 1 })
      this.keep(this.root, 0, node)
      await this.expand('0')
    } else {
      this.root = this.branch('', '', node)
      this.changed()
      await this.load(this.root, 0)
      const only = this.root.items.get(0)
      if (this.root.items.size === 1 && only && canOpen(only)) await this.expand('0')
    }
  }

  /** The file has been read to its end, so every count is now known. */
  async recount(): Promise<void> {
    const visit = async (branch: Branch, fresh: () => Promise<Node | undefined>) => {
      if (branch.count === null) {
        const node = await fresh()
        if (this.stale) return
        if (node) {
          branch.node = node
          branch.count = node.children
        }
      }
      for (const [index, inner] of branch.open) {
        await visit(inner, async () => (await this.page(branch, index, 1)).items[0])
      }
    }
    if (this.root) await visit(this.root, () => call<Node>('root', { session: this.session }))
    if (!this.stale) this.changed()
  }

  private page(branch: Branch, first: number, count: number) {
    const { id, line } = branch.node
    const args = { session: this.session, id, line, first, count }
    return call<{ items: Node[]; partial: boolean }>('children', args)
  }

  /** Rows for a branch's own children. One more loads the rest. */
  private length(branch: Branch): number {
    return branch.count ?? branch.seen + 1
  }

  /** Rows a branch takes up, with everything open inside it. */
  private size(branch: Branch): number {
    let rows = this.length(branch)
    for (const inner of branch.open.values()) rows += this.size(inner)
    return rows
  }

  get rows(): number {
    return this.root ? this.size(this.root) : 0
  }

  row(wanted: number): OutlineRow {
    let branch = this.root
    let left = wanted
    let level = 1
    descend: while (branch) {
      let next = 0
      const open = [...branch.open].toSorted((a, b) => a[0] - b[0])
      for (const [index, inner] of open) {
        const before = index - next
        if (left <= before) return this.make(branch, next + left, level, left === before ? inner : null)
        left -= before + 1
        const inside = this.size(inner)
        if (left < inside) {
          branch = inner
          level += 1
          continue descend
        }
        left -= inside
        next = index + 1
      }
      return this.make(branch, next + left, level, null)
    }
    return { place: '', address: '', level: 1, index: 0, siblings: null, node: null, branch: null }
  }

  private make(parent: Branch, index: number, level: number, open: Branch | null): OutlineRow {
    const node = parent.items.get(index) ?? null
    if (!node) void this.load(parent, index)
    const step = node?.step ?? `?${index}`
    const address = `${parent.address}/${step}`
    const place = join(parent.place, index)
    return { place, address, level, index, siblings: parent.count, node, branch: open }
  }

  private async load(branch: Branch, index: number): Promise<void> {
    // While the file is still being read, carry on from what is there.
    const next = branch.count === null && index === branch.read
    const first = next ? index : Math.floor(index / PAGE) * PAGE
    if (branch.loading.has(first)) return
    branch.loading.add(first)
    try {
      const page = await this.page(branch, first, PAGE)
      if (this.stale) return
      page.items.forEach((node, i) => this.keep(branch, first + i, node))
      if (page.partial && page.items.length < PAGE) branch.loading.delete(first)
      else if (branch.count === null && page.items.length < PAGE) {
        branch.count = first + page.items.length
      }
    } catch {
      // A damaged file ends here. A notice above the outline says so.
      if (branch.count === null) branch.count = branch.seen
    }
    this.changed()
  }

  /** The list a place is in, if everything above it is open. */
  private find(place: string): { parent: Branch; index: number } | null {
    const way = place === '' ? [] : place.split('.').map(Number)
    const index = way.pop()
    let branch = this.root
    for (const step of way) branch = branch?.open.get(step) ?? null
    return branch && index !== undefined ? { parent: branch, index } : null
  }

  async expand(place: string): Promise<void> {
    const found = this.find(place)
    const node = found?.parent.items.get(found.index)
    if (!found || !node || !canOpen(node) || found.parent.open.has(found.index)) return
    const branch = this.branch(place, `${found.parent.address}/${node.step}`, node)
    found.parent.open.set(found.index, branch)
    this.changed()
    await this.load(branch, 0)
  }

  collapse(place: string) {
    const found = this.find(place)
    if (found?.parent.open.delete(found.index)) this.changed()
  }

  collapseAll() {
    this.root?.open.clear()
    this.changed()
  }

  /** Open everything on the way to somewhere, and give its place. */
  reveal(way: Step[]): string {
    let branch = this.root
    if (!branch) return ''
    // The first step is the document itself, which has no row in JSON.
    const steps = branch.node.kind === 'element' ? way : way.slice(1)
    let place = ''
    for (const [i, step] of steps.entries()) {
      place = join(place, step.index)
      this.keep(branch, step.index, step.node)
      if (i === steps.length - 1) break
      let inner: Branch | undefined = branch.open.get(step.index)
      if (!inner) {
        inner = this.branch(place, step.address, step.node)
        branch.open.set(step.index, inner)
      }
      branch = inner
    }
    this.changed()
    return place
  }

  /** The row a place is on, or -1 if something above it is closed. */
  rowOf(place: string): number {
    if (!this.find(place) || !this.root) return -1
    let branch: Branch | null = this.root
    let row = -1
    for (const index of place.split('.').map(Number)) {
      if (!branch || index >= this.length(branch)) return -1
      row += 1 + index
      for (const [i, inner] of branch.open) if (i < index) row += this.size(inner)
      branch = branch.open.get(index) ?? null
    }
    return row
  }

  /** The row that holds this one, found without loading anything between. */
  parentRow(row: number): number {
    const { place } = this.row(row)
    return this.rowOf(place.slice(0, Math.max(0, place.lastIndexOf('.'))))
  }
}
