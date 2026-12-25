// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useEffect, useMemo, useState, useSyncExternalStore } from 'react'
import { countOn, type ReviewComment } from './comment-model'
import { ChatTextIcon } from './icons'
import { CopyButton } from './parts'
import { canOpen, type Outline } from './outline-model'
import { Tree, type TreeRow } from './Tree'
import type { Node, Step } from './types'
import { count, insideText } from './words'

const VALUES: Partial<Record<Node['kind'], string>> = {
  text: 'value-text',
  number: 'value-number',
  boolean: 'value-word',
  null: 'value-word',
}

function Label({ node, index, comments }: { node: Node; index: number; comments: number }) {
  const inside = insideText(node)
  return (
    <>
      <span className={node.name === null ? 'node-index' : 'node-name'}>
        {node.name ?? (node.kind === 'content' ? 'text' : index + 1)}
      </span>
      {node.attributes.map(([name, value]) => (
        <span key={name} className="node-attribute">
          {name}
          <span className="value-text"> {value}</span>
        </span>
      ))}
      {node.preview !== null && (
        <span className={`node-value ${VALUES[node.kind] ?? 'value-text'}`}>
          {node.preview === '' ? '(empty)' : node.preview.slice(0, 400)}
        </span>
      )}
      {node.hint && (
        <span className="node-hint">
          {node.hint.name}: {node.hint.text}
        </span>
      )}
      {inside && <span className="row-note">{inside}</span>}
      {comments > 0 && (
        <span className="row-note with-icon">
          <ChatTextIcon aria-hidden />
          {count(comments, 'comment')}
        </span>
      )}
    </>
  )
}

export function OutlineView(props: {
  outline: Outline
  textScale: number
  /** A place to show, such as a search result. */
  target: Step[] | null
  onSelect: (address: string, node: Node | null) => void
  comments: ReviewComment[]
}) {
  const { outline, target, onSelect } = props
  useSyncExternalStore(outline.subscribe, outline.snapshot)
  const [active, setActive] = useState({ place: '', address: '' })

  useEffect(() => {
    if (!target || target.length === 0) return
    const place = outline.reveal(target)
    const last = target.at(-1)
    if (last) {
      setActive({ place, address: last.address })
      onSelect(last.address, last.node)
    }
  }, [onSelect, outline, target])

  const version = outline.version
  // `version` stands for the rows, which live outside React.
  // eslint-disable-next-line react/exhaustive-deps
  const at = useMemo(() => outline.rowOf(active.place), [outline, active, version])

  const row = (index: number): TreeRow => {
    const { place, address, level, index: position, siblings, node, branch } = outline.row(index)
    return {
      key: place,
      level,
      position: position + 1,
      siblings: siblings ?? -1,
      expanded: node && canOpen(node) ? branch !== null : undefined,
      content: node ? (
        <Label node={node} index={position} comments={countOn(props.comments, address, branch !== null)} />
      ) : (
        <span className="row-note">Loading...</span>
      ),
    }
  }

  const select = (index: number) => {
    const found = outline.row(index)
    if (!found.node) return
    setActive({ place: found.place, address: found.address })
    onSelect(found.address, found.node)
  }

  const expand = (index: number, open: boolean) => {
    const { place } = outline.row(index)
    if (open) void outline.expand(place)
    else outline.collapse(place)
  }

  return (
    <div className="outline">
      <Tree
        label="Outline"
        rows={outline.rows}
        row={row}
        parentOf={(index) => outline.parentRow(index)}
        active={at}
        textScale={props.textScale}
        onActive={select}
        onOpen={(index) => {
          const { node, branch } = outline.row(index)
          if (node && canOpen(node)) expand(index, branch === null)
        }}
        onExpand={expand}
      />
      <div className="path-bar">
        <span className="quiet">Path</span>
        <code>{active.address || 'Select a row to see its path'}</code>
        {active.address && <CopyButton text={active.address} label="Copy path" />}
        <button type="button" className="button small" onClick={() => outline.collapseAll()}>
          Collapse all
        </button>
      </div>
    </div>
  )
}
