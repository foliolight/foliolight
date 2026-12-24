// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

// The Markdown that documents commonly use, drawn as elements. Text from a
// file is only ever a text node: no HTML, no anchors and no pictures, so
// nothing in it can run or be fetched.

import type { ReactNode } from 'react'
import { CopyButton } from './parts'

// Each part excludes its own opening mark, so matching stays linear.
const INLINE =
  /`([^`]+)`|\*\*([^*]+)\*\*|!\[([^[\]]*)\]\([^()]*\)|\[([^[\]]+)\]\(([^()]*)\)|\*([^*\s][^*]*)\*/g

function inline(text: string): ReactNode[] {
  const out: ReactNode[] = []
  let done = 0
  for (const found of text.matchAll(INLINE)) {
    const [whole, code, strong, picture, words, target, emphasis] = found
    out.push(text.slice(done, found.index))
    done = found.index + whole.length
    const key = found.index
    if (code !== undefined) out.push(<code key={key}>{code}</code>)
    else if (strong !== undefined) out.push(<strong key={key}>{strong}</strong>)
    else if (picture !== undefined) out.push(<span key={key} className="quiet">{`[Picture: ${picture}]`}</span>)
    else if (words !== undefined && target !== undefined) {
      const address = target.trim().split(/\s/)[0] ?? ''
      out.push(<span key={key}>{words}</span>)
      if (/^https?:\/\//i.test(address)) {
        out.push(
          <span key={`${key}-to`} className="quiet">
            {' '}
            ({address}) <CopyButton small text={address} label="Copy link" />
          </span>,
        )
      }
    } else out.push(<em key={key}>{emphasis}</em>)
  }
  out.push(text.slice(done))
  return out
}

const HEADING = /^(#{1,6})\s+(.*)$/
const ITEM = /^(\s*)([-*+]|\d{1,4}[.)])\s+(.*)$/
const ROW = /^\s*\|.*\|\s*$/
const RULE = /^[\s|:-]+$/
// Back quotes later in the line make it code within a sentence.
const FENCE = /^\s*```[^`]*$/

function cells(row: string): string[] {
  return row.trim().slice(1, -1).split('|')
}

type Block =
  | { kind: 'paragraph' | 'code'; lines: string[] }
  | { kind: 'heading'; level: number; text: string }
  | { kind: 'list'; ordered: boolean; items: { depth: number; text: string }[] }
  | { kind: 'table'; rows: string[] }

function blocks(text: string): Block[] {
  const out: Block[] = []
  let open: Block | null = null
  let fenced = false
  for (const line of text.split(/\r?\n/)) {
    if (FENCE.test(line)) {
      fenced = !fenced
      open = fenced ? { kind: 'code', lines: [] } : null
      if (open) out.push(open)
      continue
    }
    if (fenced && open?.kind === 'code') {
      open.lines.push(line)
      continue
    }
    const heading = HEADING.exec(line)
    const item = ITEM.exec(line)
    if (!line.trim()) open = null
    else if (heading) {
      const [, marks = '', words = ''] = heading
      out.push({ kind: 'heading', level: marks.length, text: words })
      open = null
    } else if (item) {
      const [, space = '', mark = '', words = ''] = item
      const ordered = /\d/.test(mark)
      // Another kind of mark at the outer level starts another list.
      if (open?.kind !== 'list' || (space.length < 2 && open.ordered !== ordered)) {
        open = { kind: 'list', ordered, items: [] }
        out.push(open)
      }
      open.items.push({ depth: Math.min(3, Math.floor(space.length / 2)), text: words })
    } else if (ROW.test(line)) {
      if (open?.kind !== 'table') {
        open = { kind: 'table', rows: [] }
        out.push(open)
      }
      open.rows.push(line)
    } else if (open?.kind === 'list' && /^\s/.test(line)) {
      const last = open.items.at(-1)
      if (last) last.text += ` ${line.trim()}`
    } else {
      if (open?.kind !== 'paragraph') {
        open = { kind: 'paragraph', lines: [] }
        out.push(open)
      }
      open.lines.push(line)
    }
  }
  return out
}

/* The blocks of one text never move, so their positions are stable keys. */
/* eslint-disable react/no-array-index-key */
function draw(block: Block, key: number, headings: boolean): ReactNode {
  if (block.kind === 'heading') {
    // Below the name of the file, which is the first heading of the page.
    const Heading = headings ? (`h${Math.min(6, block.level + 1)}` as 'h2') : 'p'
    return (
      <Heading key={key} className="md-heading">
        {inline(block.text)}
      </Heading>
    )
  }
  if (block.kind === 'code') {
    return (
      <pre key={key}>
        <code>{block.lines.join('\n')}</code>
      </pre>
    )
  }
  if (block.kind === 'list') {
    const List = block.ordered ? 'ol' : 'ul'
    return (
      <List key={key}>
        {block.items.map((item, i) => (
          <li key={i} className={item.depth ? `md-depth-${item.depth}` : undefined}>
            {inline(item.text)}
          </li>
        ))}
      </List>
    )
  }
  if (block.kind === 'table') {
    const headed = block.rows.length > 1 && RULE.test(block.rows[1] ?? '')
    // Only the line under the headings is a rule. A later row of dashes is a row.
    const rows = block.rows.filter((_, i) => !(headed && i === 1))
    return (
      <div key={key} className="md-table">
        <table>
          <tbody>
            {rows.map((row, i) => (
              <tr key={i}>
                {cells(row).map((cell, j) =>
                  headed && i === 0 ? <th key={j}>{inline(cell.trim())}</th> : <td key={j}>{inline(cell.trim())}</td>,
                )}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    )
  }
  return <p key={key}>{inline(block.lines.join('\n'))}</p>
}

/** `headings` draws them as headings, for a text that is a page of its own. */
export function Markdown({ text, headings = false }: { text: string; headings?: boolean }) {
  return <div className="markdown">{blocks(text).map((block, i) => draw(block, i, headings))}</div>
}
