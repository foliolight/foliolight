// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useEffect, useId, type ReactNode } from 'react'
import { CaretDownIcon, CaretRightIcon } from './icons'
import { pixels, useWindow } from './window'

export interface TreeRow {
  key: string
  level: number
  /** Position among its siblings, from 1. */
  position: number
  /** How many siblings, or -1 while that is not known. */
  siblings: number
  expanded?: boolean | undefined
  content: ReactNode
}

/**
 * A tree of any length. Only the rows in view are drawn, and each says where
 * it is, so a screen reader still hears "item 12 of 325, level 3".
 */
export function Tree(props: {
  label: string
  rows: number
  row: (index: number) => TreeRow
  /** The row that holds this one, where that can be told without a search. */
  parentOf?: (index: number) => number
  active: number
  textScale: number
  onActive: (index: number) => void
  onOpen: (index: number) => void
  onExpand: (index: number, open: boolean) => void
  onMenu?: (index: number, at: { x: number; y: number }) => void
}) {
  const { rows, row, active } = props
  const id = useId()
  const rowHeight = Math.round(pixels(2, props.textScale))
  const list = useWindow(rows, rowHeight)
  const { show } = list

  // Keep the active row in view when it moves, not on every scroll.
  useEffect(() => {
    if (active >= 0) show(active)
    // eslint-disable-next-line react/exhaustive-deps
  }, [active, rowHeight])

  const parentOf = (index: number) => {
    if (props.parentOf) return props.parentOf(index)
    const level = row(index).level
    let at = index - 1
    while (at >= 0 && row(at).level >= level) at -= 1
    return at
  }

  const onKeyDown = (event: React.KeyboardEvent) => {
    if (rows === 0 || event.altKey || event.ctrlKey || event.metaKey) return
    const now = Math.max(0, active)
    const here = row(now)
    const go = (to: number) => props.onActive(Math.max(0, Math.min(rows - 1, to)))
    switch (event.key) {
      case 'ArrowDown':
        go(active < 0 ? 0 : now + 1)
        break
      case 'ArrowUp':
        go(now - 1)
        break
      case 'PageDown':
        go(now + list.page)
        break
      case 'PageUp':
        go(now - list.page)
        break
      case 'Home':
        go(0)
        break
      case 'End':
        go(rows - 1)
        break
      case 'ArrowRight':
        if (here.expanded === false) props.onExpand(now, true)
        else if (here.expanded) go(now + 1)
        break
      case 'ArrowLeft':
        if (here.expanded) props.onExpand(now, false)
        else if (here.level > 1) go(parentOf(now))
        break
      case 'Enter':
      case ' ':
        props.onOpen(now)
        break
      case 'F10':
      case 'ContextMenu': {
        if (!props.onMenu || (event.key === 'F10' && !event.shiftKey)) return
        const box = document.getElementById(`${id}-${now}`)?.getBoundingClientRect()
        props.onMenu(now, { x: (box?.left ?? 0) + 32, y: box?.bottom ?? 0 })
        break
      }
      default:
        return
    }
    event.preventDefault()
  }

  const drawn: number[] = []
  if (active >= 0 && active < list.first && active < rows) drawn.push(active)
  for (let i = list.first; i < list.last; i += 1) drawn.push(i)
  if (active >= list.last && active < rows) drawn.push(active)

  return (
    <div
      ref={list.scroller}
      className="tree"
      role="tree"
      tabIndex={0}
      aria-label={props.label}
      aria-activedescendant={active >= 0 && active < rows ? `${id}-${active}` : undefined}
      onKeyDown={onKeyDown}
    >
      <div className="tree-area" role="presentation" style={{ height: list.height }}>
        {drawn.map((index) => {
          const item = row(index)
          const Caret = item.expanded ? CaretDownIcon : CaretRightIcon
          return (
            // The tree itself takes the keys, as the ARIA pattern describes.
            // eslint-disable-next-line jsx-a11y/click-events-have-key-events
            <div
              key={item.key}
              id={`${id}-${index}`}
              className="tree-row"
              role="treeitem"
              tabIndex={-1}
              aria-level={item.level}
              aria-posinset={item.position}
              aria-setsize={item.siblings}
              aria-expanded={item.expanded}
              aria-selected={index === active}
              style={{
                height: rowHeight,
                transform: `translateY(${list.top(index)}px)`,
                paddingInlineStart: `calc(var(--space-3) * ${Math.min(item.level, 12) - 1} + var(--space-2))`,
              }}
              onMouseDown={(event) => {
                // Keep the focus on the tree, where the keys are handled.
                event.preventDefault()
                list.scroller.current?.focus({ preventScroll: true })
              }}
              onClick={(event) => {
                const caret = (event.target as Element).closest('.caret')
                props.onActive(index)
                if (caret && item.expanded !== undefined) props.onExpand(index, !item.expanded)
                else props.onOpen(index)
              }}
              onContextMenu={(event) => {
                if (!props.onMenu) return
                event.preventDefault()
                props.onActive(index)
                props.onMenu(index, { x: event.clientX, y: event.clientY })
              }}
            >
              <span className="caret" aria-hidden>
                {item.expanded !== undefined && <Caret />}
              </span>
              {item.content}
            </div>
          )
        })}
      </div>
    </div>
  )
}
