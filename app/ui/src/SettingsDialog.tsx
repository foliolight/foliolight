// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useEffect, useRef, useState } from 'react'
import { asProblem, call } from './api'
import { ArrowCounterClockwiseIcon, LockIcon, MinusIcon, PlusIcon, TrashIcon } from './icons'
import { PacksDialog } from './PacksDialog'
import { Dialog, IconButton, Status } from './parts'
import type { About, Library, Theme } from './types'
import { useAnswer } from './useAnswer'
import { failureText } from './words'

const THEMES: [Theme, string][] = [
  ['system', 'Follow system'],
  ['light', 'Light'],
  ['dark', 'Dark'],
]

function Locked() {
  return (
    <p className="quiet with-icon">
      <LockIcon aria-hidden />
      Managed by your organization
    </p>
  )
}

function LibraryRow(props: { library: Library; run: (command: string, args: object) => void }) {
  const { library, run } = props
  const [name, setName] = useState(library.name)
  const [asking, setAsking] = useState(false)
  const id = `library-${library.id}`
  return (
    <li>
      <label htmlFor={id}>Name</label>
      <input
        id={id}
        value={name}
        maxLength={100}
        onChange={(event) => setName(event.target.value)}
        onBlur={() => {
          if (name.trim() && name !== library.name) run('renameLibrary', { library: library.id, name })
          else setName(library.name)
        }}
      />
      <p className="quiet path">{library.path}</p>
      {asking ? (
        <div className="actions">
          <p>Remove it from Foliolight? The files stay where they are.</p>
          <button
            type="button"
            className="button danger"
            onClick={() => run('removeLibrary', { library: library.id })}
          >
            Remove
          </button>
          <button type="button" className="button" onClick={() => setAsking(false)}>
            Keep
          </button>
        </div>
      ) : (
        <button type="button" className="button small" onClick={() => setAsking(true)}>
          <TrashIcon aria-hidden />
          Remove from Foliolight
        </button>
      )}
    </li>
  )
}

interface OwnView {
  id: string
  file: string
  name: string
  problem: string | null
}

/** The views made on this computer. */
function OwnViews({ run }: { run: (command: string, args: object) => Promise<void> }) {
  const [again, setAgain] = useState(0)
  const [asking, setAsking] = useState<string | null>(null)
  const { value } = useAnswer<OwnView[]>('ownViews', { again })
  if (!value || value.length === 0) return null
  const remove = async (view: string) => {
    await run('removeView', { view })
    setAsking(null)
    setAgain((n) => n + 1)
  }
  return (
    <fieldset>
      <legend>Your views</legend>
      <ul className="libraries">
        {value.map((view) => (
          <li key={view.file}>
            <p>{view.name || view.file}</p>
            <p className="quiet path">{view.id || view.file}</p>
            {view.problem && <Status tone="warning">{`This view cannot be used: ${view.problem}`}</Status>}
            {asking === view.file ? (
              <div className="actions">
                <p>Delete this view? Folders that use it go back to having none.</p>
                <button type="button" className="button danger" onClick={() => void remove(view.id)}>
                  Delete
                </button>
                <button type="button" className="button" onClick={() => setAsking(null)}>
                  Keep
                </button>
              </div>
            ) : (
              view.id && (
                <button
                  type="button"
                  className="button small"
                  aria-label={`Delete the view ${view.name}`}
                  onClick={() => setAsking(view.file)}
                >
                  <TrashIcon aria-hidden />
                  Delete
                </button>
              )
            )}
          </li>
        ))}
      </ul>
    </fieldset>
  )
}

/** Saved when the field is left, not with every letter. */
function AuthorName(props: { name: string; disabled: boolean; onChange: (name: string) => void }) {
  const [name, setName] = useState(props.name)
  const save = () => {
    if (name.trim() !== props.name) props.onChange(name.trim())
  }
  return (
    <label className="author-name">
      <span>Name shown with your comments</span>
      <input
        value={name}
        maxLength={100}
        disabled={props.disabled}
        onChange={(event) => setName(event.target.value)}
        onBlur={save}
        onKeyDown={(event) => event.key === 'Enter' && save()}
      />
    </label>
  )
}

export function SettingsDialog(props: {
  about: About
  onChange: (about: About) => void
  onClose: () => void
}) {
  const { about } = props
  const { comments, links, libraries } = about.settings
  // What was just chosen shows at once, before it has been saved.
  const [chosen, setChosen] = useState<Partial<About['settings']['ui']>>({})
  const ui = { ...about.settings.ui, ...chosen }
  const [error, setError] = useState('')
  const [packs, setPacks] = useState(false)
  const packsButton = useRef<HTMLButtonElement>(null)
  const wasPacks = useRef(false)
  useEffect(() => {
    // Coming back from the packs, go on from where they were opened.
    if (!packs && wasPacks.current) packsButton.current?.focus()
    wasPacks.current = packs
  }, [packs])
  const queue = useRef<Promise<void>>(Promise.resolve())
  const waiting = useRef(0)
  const locked = (name: string) => about.locked.some((l) => name === l || name.startsWith(`${l}.`))

  const run = async (command: string, args: object) => {
    try {
      await call(command, args)
      props.onChange(await call<About>('state'))
      setError('')
    } catch (problem) {
      setError(failureText(asProblem(problem).code).what)
    }
  }
  const set = (name: string, value: unknown) => {
    if (name.startsWith('ui.')) setChosen((c) => ({ ...c, [name.slice(3)]: value }))
    // One at a time, so an earlier answer never replaces a later choice.
    waiting.current += 1
    queue.current = queue.current
      .then(() => run('changeSettings', { [name]: value }))
      .finally(() => {
        waiting.current -= 1
        if (waiting.current === 0) setChosen({})
      })
  }
  const scaleLocked = locked('ui.textScale')

  if (packs) {
    return (
      <PacksDialog
        locked={locked}
        onChange={async () => props.onChange(await call<About>('state'))}
        onClose={() => setPacks(false)}
      />
    )
  }
  return (
    <Dialog
      title="Settings"
      wide
      onClose={props.onClose}
      footer={
        <button type="button" className="button primary" onClick={props.onClose}>
          Done
        </button>
      }
    >
      {error && <Status tone="danger">{error}</Status>}
      {!about.settingsSaved && (
        <Status tone="warning">
          Settings cannot be saved on this computer. Changes last until you close Foliolight.
        </Status>
      )}
      {about.problems.length > 0 && (
        <Status tone="warning">
          {`Some saved settings could not be used, so the defaults apply: ${about.problems.join(', ')}.`}
        </Status>
      )}

      <fieldset disabled={locked('ui.theme')}>
        <legend>Theme</legend>
        <div className="choices">
          {THEMES.map(([value, label]) => (
            <label key={value}>
              <input
                type="radio"
                name="theme"
                checked={ui.theme === value}
                onChange={() => set('ui.theme', value)}
              />
              {label}
            </label>
          ))}
        </div>
        {locked('ui.theme') && <Locked />}
      </fieldset>

      <fieldset disabled={scaleLocked}>
        <legend>Text size</legend>
        <p className="quiet">Changes text, rows and spacing together. Zoom (Ctrl+Plus) is separate.</p>
        <div className="scale">
          <IconButton
            label="Smaller text"
            disabled={scaleLocked || ui.textScale <= 90}
            onClick={() => set('ui.textScale', ui.textScale - 10)}
          >
            <MinusIcon aria-hidden />
          </IconButton>
          <input
            type="range"
            aria-label="Text size in percent"
            min={90}
            max={160}
            step={10}
            value={ui.textScale}
            onChange={(event) => set('ui.textScale', Number(event.target.value))}
          />
          <IconButton
            label="Larger text"
            disabled={scaleLocked || ui.textScale >= 160}
            onClick={() => set('ui.textScale', ui.textScale + 10)}
          >
            <PlusIcon aria-hidden />
          </IconButton>
          <output>{ui.textScale}%</output>
          <button
            type="button"
            className="button small"
            disabled={ui.textScale === 100}
            onClick={() => set('ui.textScale', 100)}
          >
            <ArrowCounterClockwiseIcon aria-hidden />
            Reset to 100%
          </button>
        </div>
        <div className="sample">
          <p>The quick brown fox jumps over the lazy dog.</p>
          <p className="quiet">example-report-2026-10.json, 1.4 MB, 2026-10-14</p>
        </div>
        {scaleLocked && <Locked />}
      </fieldset>

      <fieldset disabled={locked('ui.reduceMotion')}>
        <legend>Motion</legend>
        <label>
          <input
            type="checkbox"
            checked={ui.reduceMotion === 'always'}
            onChange={(event) => set('ui.reduceMotion', event.target.checked ? 'always' : 'system')}
          />
          Always reduce motion
        </label>
      </fieldset>

      <fieldset disabled={locked('links.launch.unknownTypes')}>
        <legend>Files</legend>
        <label>
          <input
            type="checkbox"
            checked={links.launch.unknownTypes === 'block'}
            onChange={(event) =>
              set('links.launch.unknownTypes', event.target.checked ? 'block' : 'confirm')
            }
          />
          Do not open file types Foliolight does not know in other applications
        </label>
        {locked('links.launch.unknownTypes') && <Locked />}
      </fieldset>

      <fieldset>
        <legend>Comments</legend>
        <AuthorName
          key={comments.author}
          name={comments.author}
          disabled={locked('comments.author')}
          onChange={(name) => set('comments.author', name)}
        />
        <label>
          <input
            type="checkbox"
            checked={comments.storeExcerpts}
            disabled={locked('comments.storeExcerpts')}
            onChange={(event) => set('comments.storeExcerpts', event.target.checked)}
          />
          Keep a short excerpt of the document with each comment
        </label>
        {(locked('comments.author') || locked('comments.storeExcerpts')) && <Locked />}
      </fieldset>

      {libraries.length > 0 && (
        <fieldset disabled={locked('libraries')}>
          <legend>Libraries</legend>
          <ul className="libraries">
            {libraries.map((library) => (
              <LibraryRow
                key={library.id}
                library={library}
                run={(command, args) => void run(command, args)}
              />
            ))}
          </ul>
        </fieldset>
      )}
      <OwnViews run={run} />
      <fieldset>
        <legend>View packs</legend>
        <p className="quiet">Sets of views that came with Foliolight or that others made.</p>
        <button ref={packsButton} type="button" className="button" onClick={() => setPacks(true)}>
          Manage view packs…
        </button>
      </fieldset>
      <p className="quiet">{`Foliolight ${about.version}${about.portable ? ', portable' : ''}`}</p>
    </Dialog>
  )
}
