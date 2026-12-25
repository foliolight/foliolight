// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import {
  CheckCircleIcon,
  InfoIcon,
  MinusCircleIcon,
  WarningIcon,
  XCircleIcon,
} from './icons'
import { useState } from 'react'
import { EmbeddedFile, FileLink, ItemLink, OtherItems, isEmbedded } from './LinkedValues'
import { Markdown } from './Markdown'
import { CopyButton } from './parts'
import { NOT_STATED, cellText, valueText } from './values'
import type { Cell, Filled, Json, Shape, Tone } from './view-types'
import { nameText } from './words'

const ICONS = {
  neutral: MinusCircleIcon,
  success: CheckCircleIcon,
  warning: WarningIcon,
  danger: XCircleIcon,
  info: InfoIcon,
}

/** Longest text drawn before "Show all". */
const LONG = 1200

export function Badge(props: { tone: Tone; children: string }) {
  const Icon = ICONS[props.tone]
  return (
    <span className={`badge badge-${props.tone}`}>
      <Icon weight="fill" aria-hidden />
      {props.children}
    </span>
  )
}

export function NotStated() {
  return <span className="not-stated">{NOT_STATED}</span>
}

/** A value in a table. */
export function CellValue({ cell, shape }: { cell: Cell; shape: Shape }) {
  if (cell === null) return <NotStated />
  if (typeof cell !== 'string') {
    return (
      <span title="This value is not in the form this view expects. It is shown as written.">
        <WarningIcon className="odd" weight="fill" role="img" aria-label="Not in the expected form" /> {cell.unreadable}
      </span>
    )
  }
  const tone = shape.format === 'badge' ? shape.badges.find(([v]) => v === cell)?.[1] : undefined
  if (shape.format === 'badge') return <Badge tone={tone ?? 'neutral'}>{valueText(cell, shape)}</Badge>
  if (shape.format === 'code') return <code>{cell}</code>
  return <>{cellText(cell, shape)}</>
}

function LongText({ text, markdown }: { text: string; markdown?: boolean }) {
  const [all, setAll] = useState(false)
  const draw = (part: string) => (markdown ? <Markdown text={part} /> : <span className="prose">{part}</span>)
  if (text.length <= LONG || all) return draw(text)
  return (
    <>
      {draw(`${text.slice(0, LONG)}...`)}
      <button type="button" className="button small" onClick={() => setAll(true)}>
        Show all {text.length.toLocaleString()} characters
      </button>
    </>
  )
}

/** Any value, however deep. Only text is ever drawn from a file. */
function Any({ value, shape, depth = 0 }: { value: Json; shape: Shape; depth?: number }) {
  if (value === null || value === '') return <NotStated />
  if (isEmbedded(value)) return <EmbeddedFile value={value} />
  if (Array.isArray(value)) {
    if (value.length === 0) return <NotStated />
    return (
      <ul className="plain-list">
        {value.map((item, i) => (
          // The order never changes, so the position is a stable key.
          // eslint-disable-next-line react/no-array-index-key
          <li key={i}>
            <Any value={item} shape={shape} depth={depth + 1} />
          </li>
        ))}
      </ul>
    )
  }
  if (typeof value === 'object') {
    const fields = Object.entries(value)
    if (fields.length === 0) return <NotStated />
    if (depth > 12) return <code>{JSON.stringify(value)}</code>
    return (
      <dl className="inner-fields">
        {fields.map(([name, inner]) => (
          <div key={name}>
            <dt>{nameText(name)}</dt>
            <dd>
              <Any value={inner} shape={{ format: 'text', labels: [], badges: [] }} depth={depth + 1} />
            </dd>
          </div>
        ))}
      </dl>
    )
  }
  const text = String(value)
  if (shape.format === 'uuid-link') return <ItemLink id={text} />
  if (shape.format === 'file-link') return <FileLink href={text} />
  if (shape.format === 'markdown') return <LongText markdown text={text} />
  if (shape.format === 'url' || /^https?:\/\/\S+$/.test(text)) {
    return (
      <span className="url">
        <span>{text}</span>
        <CopyButton small bare text={text} label="Copy link" />
      </span>
    )
  }
  if (shape.format === 'badge') return <CellValue cell={text} shape={shape} />
  if (shape.format === 'code') return <code>{text}</code>
  return <LongText text={valueText(text, shape)} />
}

export function Values({ field }: { field: Filled }) {
  const { values } = field
  if (values.length === 0) return <NotStated />
  const [only] = values
  const plain = values.filter((v) => typeof v === 'string' || typeof v === 'number')
  // An address of something on the web is no name of an item in a file here.
  const isRemote = plain.some((v) => /^[a-z][a-z0-9+.-]*:\/\//i.test(String(v)))
  if (field.link && plain.length === values.length && !isRemote) {
    const ids = [...new Set(plain.map(String))]
    return <OtherItems link={field.link} ids={ids.map((id) => ({ id, shown: valueText(id, field) }))} />
  }
  return <Any value={values.length === 1 && only !== undefined ? only : values} shape={field} />
}

/** Marks what a search found, and brings it into sight. */
export interface Mark {
  /** The field, or null for all of them. */
  field: number | null
  reveal: (element: HTMLElement | null) => void
}

/** What makes an element the one that was found. */
export function marked(mark: Mark | null | undefined | false) {
  return mark ? { ref: mark.reveal, 'data-found': true } : {}
}

/** Values this long get a line of their own where fields stand side by side. */
const WIDE = 120

export function FieldList({ fields, mark, spread }: { fields: Filled[]; mark?: Mark | null; spread?: boolean }) {
  const wide = (field: Filled) => spread && JSON.stringify(field.values).length > WIDE
  return (
    <dl className={spread ? 'field-list spread' : 'field-list'} {...marked(mark?.field === null && mark)}>
      {fields.map((field, i) => (
        <div
          // eslint-disable-next-line react/no-array-index-key
          key={`${field.label}-${i}`}
          className={wide(field) ? 'wide' : undefined}
          {...marked(mark?.field === i && mark)}
        >
          <dt>{field.label}</dt>
          <dd>
            <Values field={field} />
          </dd>
        </div>
      ))}
    </dl>
  )
}
