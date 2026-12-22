// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { call } from './api'
import type { Node, Step } from './types'

const PAGE = 200

interface Branch {
  address: string
  node: Node
  /** How many children, or null while that is not known. */
  count: number | null
  items: Map<number, Node>
  open: Map<number, Branch>
  loading: Set<number>
}

export interface OutlineRow {
  address: string
  level: number
  index: number
  siblings: number | null
  /** Missing until its page arrives. */
  node: Node | null
  branch: Branch | null
}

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

  private branch(address: string, node: Node): Branch {
    const count = node.children
    return { address, node, count, items: new Map(), open: new Map(), loading: new Set() }
  }

  /** Start with the document's own contents showing. */
  async start(): Promise<void> {
    const node = await call<Node>('root', { session: this.session })
    if (this.stale) return
    if (node.kind === 'element') {
      // An XML document has one main element, shown as the first row.
      this.root = this.branch('', { ...node, children: 1 })
      this.root.items.set(0, node)
      await this.expand(`/${node.step}`)
    } else {
      this.root = this.branch('', node)
      this.changed()
      await this.load(this.root, 0)
      const only = this.root.items.get(0)
      if (this.root.items.size === 1 && only && canOpen(only)) await this.expand(`/${only.step}`)
    }
  }

  /** The file has been read to its end, so every count is now known. */
  async recount(): Promise<void> {
    const unknown: Branch[] = []
    const visit = (branch: Branch) => {
      if (branch.count === null) unknown.push(branch)
      for (const inner of branch.open.values()) visit(inner)
    }
    if (this.root) visit(this.root)
    for (const branch of unknown) {
      const way = await this.ask(branch.address)
      const node = way.at(-1)?.node
      if (node) {
        branch.node = node
        branch.count = node.children
      }
    }
    this.changed()
  }

  private async ask(address: string): Promise<Step[]> {
    return call<Step[]>('find', { session: this.session, address })
  }

  /** Rows a branch takes up, with everything open inside it. */
  private size(branch: Branch): number {
    let rows = branch.count ?? this.known(branch) + 1
    for (const inner of branch.open.values()) rows += this.size(inner)
    return rows
  }

  /** Children read so far, when the total is not known. */
  private known(branch: Branch): number {
    return branch.items.size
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
    return { address: '', level: 1, index: 0, siblings: null, node: null, branch: null }
  }

  private make(parent: Branch, index: number, level: number, open: Branch | null): OutlineRow {
    const node = parent.items.get(index) ?? null
    if (!node) void this.load(parent, index)
    const step = node?.step ?? `?${index}`
    const address = `${parent.address}/${step}`
    return { address, level, index, siblings: parent.count, node, branch: open }
  }

  private async load(branch: Branch, index: number): Promise<void> {
    const known = branch.count !== null
    const first = known ? Math.floor(index / PAGE) * PAGE : branch.items.size
    if (branch.loading.has(first)) return
    branch.loading.add(first)
    try {
      const page = await call<{ items: Node[]; partial: boolean }>('children', {
        session: this.session,
        id: branch.node.id,
        line: branch.node.line,
        first,
        count: PAGE,
      })
      if (this.stale) return
      page.items.forEach((node, i) => branch.items.set(first + i, node))
      if (page.partial && page.items.length < PAGE) branch.loading.delete(first)
      else if (branch.count === null && page.items.length < PAGE) {
        branch.count = first + page.items.length
      }
    } catch {
      // A damaged file ends here. A notice above the outline says so.
      if (branch.count === null) branch.count = branch.items.size
    }
    this.changed()
  }

  private find(address: string): { parent: Branch; index: number } | null {
    let branch = this.root
    while (branch) {
      const at: string = branch.address
      for (const [index, node] of branch.items) {
        if (`${at}/${node.step}` === address) return { parent: branch, index }
      }
      branch = [...branch.open.values()].find((b) => address.startsWith(`${b.address}/`)) ?? null
    }
    return null
  }

  async expand(address: string): Promise<void> {
    const found = this.find(address)
    const node = found?.parent.items.get(found.index)
    if (!found || !node || !canOpen(node) || found.parent.open.has(found.index)) return
    const branch = this.branch(address, node)
    found.parent.open.set(found.index, branch)
    this.changed()
    await this.load(branch, 0)
  }

  collapse(address: string) {
    const found = this.find(address)
    if (found?.parent.open.delete(found.index)) this.changed()
  }

  collapseAll() {
    this.root?.open.clear()
    this.changed()
  }

  /** Open everything on the way to a place, and say which row it is on. */
  reveal(way: Step[]): number {
    let branch = this.root
    if (!branch) return -1
    let row = 0
    // The first step is the document itself, which has no row in JSON.
    const steps = branch.node.kind === 'element' ? way : way.slice(1)
    steps.forEach((step, i) => {
      if (!branch) return
      branch.items.set(step.index, step.node)
      row += step.index
      for (const [index, inner] of branch.open) {
        if (index < step.index) row += this.size(inner)
      }
      if (i === steps.length - 1) return
      let inner: Branch | undefined = branch.open.get(step.index)
      if (!inner) {
        inner = this.branch(step.address, step.node)
        branch.open.set(step.index, inner)
      }
      row += 1
      branch = inner
    })
    this.changed()
    return row
  }

  /** The row an address is on, if everything above it is open. */
  rowOf(address: string): number {
    const found = this.find(address)
    if (!found) return -1
    let row = 0
    let branch = this.root
    while (branch) {
      const here: Branch = branch
      const target: number =
        here === found.parent
          ? found.index
          : ([...here.open].find(([, b]) => address.startsWith(`${b.address}/`))?.[0] ?? -1)
      if (target < 0) return -1
      row += target
      for (const [index, inner] of here.open) if (index < target) row += this.size(inner)
      if (here === found.parent) return row
      row += 1
      branch = here.open.get(target) ?? null
    }
    return -1
  }
}
