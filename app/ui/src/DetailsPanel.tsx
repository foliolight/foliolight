// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useEffect, useState } from 'react'
import { asProblem, call } from './api'
import { CopyButton, Status } from './parts'
import type { Node } from './types'
import { failureText, insideText, kindText } from './words'

/** Longest text drawn at once. The rest is one button away. */
const SHOWN = 20_000

export function DetailsPanel(props: {
  session: number | null
  selected: { address: string; node: Node } | null
  onShowSource: ((line: number) => void) | null
}) {
  const { session, selected } = props
  const [text, setText] = useState<string | null>(null)
  const [problem, setProblem] = useState('')
  const [all, setAll] = useState(false)
  const node = selected?.node ?? null
  const holds = node?.kind === 'object' || node?.kind === 'list' || (node?.kind === 'element' && node.preview === null)

  useEffect(() => {
    setText(node?.preview ?? null)
    setProblem('')
    setAll(false)
    if (!node?.shortened || session === null) return
    let stop = false
    call<{ text: string | null }>('value', { session, id: node.id, line: node.line })
      .then((value) => !stop && setText(value.text))
      .catch((error) => !stop && setProblem(failureText(asProblem(error).code).what))
    return () => {
      stop = true
    }
  }, [node, session])

  if (!selected || !node) {
    return <p className="empty-note">Select a row to see its details.</p>
  }
  const shown = all ? text : text?.slice(0, SHOWN)
  return (
    <div className="details">
      <h3>{node.name ?? `Item ${Number(node.step) + 1 || ''}`}</h3>
      <dl>
        <dt>Kind</dt>
        <dd>{kindText(node.kind)}</dd>
        {insideText(node) && (
          <>
            <dt>Holds</dt>
            <dd>{insideText(node)}</dd>
          </>
        )}
        {node.attributes.map(([name, value]) => (
          <div key={name} className="pair">
            <dt>{name}</dt>
            <dd>{value}</dd>
          </div>
        ))}
        {props.onShowSource && (
          <>
            <dt>Line</dt>
            <dd>{node.line.toLocaleString()}</dd>
          </>
        )}
      </dl>
      {!holds && (
        <>
          <h4>Value</h4>
          <p className="value">{shown === '' ? '(empty)' : shown}</p>
          {text !== null && text.length > SHOWN && !all && (
            <button type="button" className="button small" onClick={() => setAll(true)}>
              Show all of it
            </button>
          )}
        </>
      )}
      {problem && <Status tone="danger">{problem}</Status>}
      <div className="actions">
        {!holds && text !== null && <CopyButton text={text} label="Copy value" />}
        {props.onShowSource && (
          <button type="button" className="button" onClick={() => props.onShowSource?.(node.line)}>
            Show in source
          </button>
        )}
      </div>
    </div>
  )
}
