// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useCallback, useId, useRef, useState } from 'react'
import { DotsThreeIcon, ListChecksIcon } from './icons'
import { Dialog, Menu, type MenuItem, Notice, Status } from './parts'
import { useAnswer } from './useAnswer'
import type { Check, Fit, Provided, Recognition, ViewsAnswer } from './view-types'
import { differenceText } from './words'

const option = (v: { id: string; name: string }) => (
  <option key={v.id} value={v.id}>
    {v.name}
  </option>
)

/** Which view a file is shown with, and whether its folder keeps it. */
export function ViewSelect(props: {
  views: ViewsAnswer
  active: string | null
  /** The view shown is from the package, and nothing vouches for it. */
  unsigned: boolean
  onChoose: (view: string | null) => void
  onBind: (view: string | null) => void
  /** Build a view, or change the one shown. Null while the file is read. */
  onBuild: (() => void) | null
}) {
  const { views, active } = props
  const id = useId()
  const matching = views.all.filter((v) => views.matching.includes(v.id))
  const others = views.all.filter((v) => !views.matching.includes(v.id))
  const provided = views.provided?.views ?? []
  // A view from a package cannot be kept for a folder or changed: install it first.
  const theirs = active?.startsWith('provider:') ?? false
  const changeable = active !== null && active !== views.plain && !theirs
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null)
  const menuButton = useRef<HTMLButtonElement>(null)
  const closeMenu = useCallback(() => setMenu(null), [setMenu])
  // Seldom needed, so they do not take room from the file.
  const items: MenuItem[] = [
    ...(views.canBind && changeable && active !== views.bound?.view
      ? [{ label: 'Use for this folder', run: () => props.onBind(active) }]
      : []),
    ...(props.onBuild && changeable ? [{ label: 'Change this view', run: props.onBuild }] : []),
    ...(active !== null && active === views.bound?.view
      ? [{ label: 'Stop using for this folder', run: () => props.onBind(null) }]
      : []),
  ]
  return (
    <div className="view-choice">
      <label htmlFor={id}>View</label>
      <select id={id} value={active ?? ''} onChange={(event) => props.onChoose(event.target.value || null)}>
        <option value="">None</option>
        {views.plain && <option value={views.plain}>Plain table</option>}
        {provided.length > 0 && <optgroup label="Suggested by the provider">{provided.map(option)}</optgroup>}
        {matching.length > 0 && <optgroup label="Made for this kind of file">{matching.map(option)}</optgroup>}
        <optgroup label={matching.length > 0 ? 'Other views' : 'Views'}>{others.map(option)}</optgroup>
      </select>
      {props.unsigned && <Status tone="warning">From the package, not signed</Status>}
      {props.onBuild && !changeable && (
        <button type="button" className="button small" onClick={props.onBuild}>
          Build a view
        </button>
      )}
      {items.length > 0 && (
        <button
          type="button"
          className="button small"
          aria-label="View options"
          aria-haspopup="menu"
          aria-expanded={menu !== null}
          ref={menuButton}
          onClick={(event) => {
            const box = event.currentTarget.getBoundingClientRect()
            setMenu(menu ? null : { x: box.left, y: box.bottom + 4 })
          }}
        >
          <DotsThreeIcon aria-hidden />
          Options
        </button>
      )}
      {menu && <Menu label="View options" at={menu} items={items} onClose={closeMenu} button={menuButton} />}
    </div>
  )
}

/** Offer the view made for a file. Nothing changes until someone agrees. */
export function Suggestion(props: {
  views: ViewsAnswer
  onUse: (view: string, forFolder: boolean) => void
  onBuild: (() => void) | null
  onDismiss: () => void
}) {
  const { recognition, matching, all, canBind } = props.views
  const best = all.find((v) => v.id === matching[0])
  if (!best) return null
  const matches = recognition.result !== 'looks-like'
  const differences = recognition.formats[0]?.differences ?? []
  return (
    <Notice
      tone={matches ? 'matches' : 'lookslike'}
      title={matches ? `Matches: ${best.name}` : `Looks like: ${best.name}`}
      onDismiss={props.onDismiss}
      actions={
        <>
          {canBind && (
            <button type="button" className="button primary" onClick={() => props.onUse(best.id, true)}>
              Use this view for the folder
            </button>
          )}
          <button
            type="button"
            className={canBind ? 'button' : 'button primary'}
            onClick={() => props.onUse(best.id, false)}
          >
            {canBind ? 'Just this file' : 'Use this view'}
          </button>
          {props.onBuild && (
            <button type="button" className="button" onClick={props.onBuild}>
              Build my own view
            </button>
          )}
        </>
      }
    >
      {matches ? (
        <p>This file has the structure this view was made for.</p>
      ) : (
        <Differences recognition={recognition} />
      )}
      {!matches && differences.length === 0 && recognition.issues.length === 0 && (
        <p>It has some of the fields this view was made for.</p>
      )}
    </Notice>
  )
}

const VOUCHED: Record<string, string> = {
  signed: 'It is signed with a key you trust for',
  pinned: 'This exact pack was approved. It names itself',
}

/** What came with the package. Nothing changes until someone agrees. */
export function ProvidedNotice(props: {
  provided: Provided
  onUse: (view: string) => void
  onDismiss: () => void
}) {
  const { provided } = props
  if (provided.refused !== undefined) {
    return (
      <Notice tone="warning" title="The provider's views are not offered" onDismiss={props.onDismiss}>
        <p>{`${provided.refused} The pack is in ${provided.folder}.`}</p>
        {provided.detail && <p className="path">{provided.detail}</p>}
      </Notice>
    )
  }
  const { views, trust } = provided
  const first = views[0]
  if (!first) return null
  return (
    <Notice
      tone="info"
      title={views.length === 1 ? `Suggested by the provider: ${first.name}` : 'Views suggested by the provider'}
      onDismiss={props.onDismiss}
      actions={views.slice(0, 3).map((v) => (
        <button key={v.id} type="button" className="button" onClick={() => props.onUse(v.id)}>
          {views.length === 1 ? 'Use this view' : `Use ${v.name}`}
        </button>
      ))}
    >
      <p>
        {trust === 'signed'
          ? `This package comes with ${provided.name}, from ${provided.publisher}.`
          : `This package comes with a view pack calling itself ${provided.name}, by ${provided.publisher}.`}
      </p>
      <p>
        {VOUCHED[trust]
          ? `${VOUCHED[trust]} ${provided.namespace}.`
          : 'Nothing vouches for it: anyone who can change the package could have made it.'}
      </p>
      <p>
        {/\.zip\//i.test(provided.folder)
          ? 'To keep its views for other files, extract the archive, then install the pack in Settings, under View packs.'
          : 'To keep its views for other files, install the pack in Settings, under View packs.'}
      </p>
    </Notice>
  )
}

export function Differences({ recognition }: { recognition: Recognition }) {
  const differences = recognition.formats[0]?.differences ?? []
  const texts = [
    ...(recognition.otherVersion ? [`It names another version: ${recognition.otherVersion}`] : []),
    ...differences.map(differenceText),
    ...recognition.issues.map((i) => `Line ${i.line.toLocaleString()}: ${i.message}`),
  ]
  if (texts.length === 0) return null
  return (
    <>
      <p>It differs from the published structure:</p>
      <ul className="plain-list">
        {texts.slice(0, 6).map((text) => (
          <li key={text}>{text}</li>
        ))}
        {texts.length > 6 && <li>{`${(texts.length - 6).toLocaleString()} more`}</li>}
      </ul>
    </>
  )
}

/** What a view expected and did not find, and what it does not show. */
export function FitNotice(props: {
  name: string
  fit: Fit
  dismissed: string[]
  onAdd: (() => void) | null
  onLater: () => void
  onNever: (() => void) | null
}) {
  const { fit } = props
  const fresh = fit.new.filter((f) => !props.dismissed.includes(f.name))
  if (fresh.length === 0 && fit.blank.length === 0) return null
  return (
    <Notice
      compact
      tone="info"
      title={fresh.length > 0 ? 'This file has fields this view does not show' : 'Not stated in this file'}
      onDismiss={props.onLater}
      actions={
        fresh.length > 0 &&
        (props.onAdd || props.onNever) && (
          <>
            {props.onAdd && (
              <button type="button" className="button small" onClick={props.onAdd}>
                Add the new fields to this view
              </button>
            )}
            {props.onNever && (
              <button type="button" className="button small" onClick={props.onNever}>
                Don't show again for these fields
              </button>
            )}
          </>
        )
      }
    >
      {fresh.length > 0 && <p>{`Not shown: ${fresh.map((f) => f.label).join(', ')}. Outline shows them.`}</p>}
      {fit.blank.length > 0 && <p>{`${fresh.length > 0 ? 'Not stated: ' : ''}${fit.blank.join(', ')}.`}</p>}
    </Notice>
  )
}

/** Compare the file with its published structure. For information only. */
export function StructureCheck(props: {
  session: number
  format: string
  /** Check without being asked. */
  auto: boolean
  onLine: (line: number) => void
}) {
  const [asked, setAsked] = useState(false)
  const [open, setOpen] = useState(false)
  const run = props.auto || asked
  const { value, problem } = useAnswer<Check>(
    'structure',
    run ? { session: props.session, format: props.format } : null,
  )
  const count = value?.issues.length ?? 0
  const words = !run
    ? 'Check structure'
    : problem
      ? 'Structure not checked'
      : !value
        ? 'Checking structure...'
        : count === 0
          ? 'Structure: no differences'
          : `Structure: ${count.toLocaleString()}${value.more ? '+' : ''} ${count === 1 ? 'difference' : 'differences'}`
  if (problem?.code === 'no-view') return null
  return (
    <>
      <button
        type="button"
        className="button small"
        disabled={run && !value && !problem}
        onClick={() => {
          setAsked(true)
          setOpen(true)
        }}
      >
        <ListChecksIcon aria-hidden />
        {words}
      </button>
      {open && (value || problem) && (
        <Dialog
          wide
          title="Structure check"
          onClose={() => setOpen(false)}
          footer={
            <button type="button" className="button primary" onClick={() => setOpen(false)}>
              Close
            </button>
          }
        >
          {problem && <Status tone="warning">{`The check could not finish: ${problem.detail || problem.code}`}</Status>}
          {value && (
            <>
              <p>
                {`This compares the file with the published structure of ${value.name}. It is for information only. It says nothing about whether the content is right.`}
              </p>
              <p className="quiet path">{value.source}</p>
              {value.sampled && <p>The file is large, so only part of it was compared.</p>}
              {value.partial && <p>Part of the published structure uses rules this check does not read.</p>}
              {count === 0 ? (
                <Status tone="matches">No differences found.</Status>
              ) : (
                <ul className="issues">
                  {value.issues.map((issue, i) => (
                    // The order never changes, so the position is a stable key.
                    // eslint-disable-next-line react/no-array-index-key
                    <li key={i}>
                      <button
                        type="button"
                        className="button small"
                        onClick={() => {
                          setOpen(false)
                          props.onLine(issue.line)
                        }}
                      >
                        Line {issue.line.toLocaleString()}
                      </button>
                      <div>
                        <p>{issue.message}</p>
                        <code className="path">{issue.address || '/'}</code>
                      </div>
                    </li>
                  ))}
                </ul>
              )}
              {value.more && <p>There are more differences than shown here.</p>}
            </>
          )}
        </Dialog>
      )}
    </>
  )
}
