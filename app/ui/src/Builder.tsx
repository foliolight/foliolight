// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useCallback, useEffect, useRef, useState } from 'react'
import { asProblem, call, type Problem } from './api'
import { edit, object, text, type Draft, type Mistake, type Obj, whereWords } from './builder-model'
import { ContentStep } from './BuilderContent'
import { DetailsStep } from './BuilderDetails'
import { LayoutStep } from './BuilderLayout'
import { SampleStep, SaveStep } from './BuilderSteps'
import { DocumentView, type Chosen } from './DocumentView'
import { ArrowClockwiseIcon, ArrowCounterClockwiseIcon, XIcon } from './icons'
import { Dialog, FailurePanel, IconButton, Status, useKeptFocus } from './parts'
import type { Settings } from './types'
import { useAnswer } from './useAnswer'
import type { ViewAnswer, ViewsAnswer } from './view-types'
import { count } from './words'

/** What to start from: this file, or a view, with the file's new fields. */
export interface Building {
  from: string | null
  add: boolean
}

/** What a draft looks like after it was checked. */
export interface Checked {
  /** The id to show it by, or null while it has mistakes. */
  id: string | null
  errors: Mistake[]
  warnings: Mistake[]
  text: string
  extends: boolean
}

export interface StepProps {
  session: number
  draft: Draft
  /** The view as it was at the start. */
  start: Obj
  view: Obj
  /**
   * Take a new version. Changes with the same key are undone together. After
   * waiting for something, give a function, which gets the view as it is then.
   */
  change: (view: Obj | ((now: Obj) => Obj), key?: string) => void
  /** What a part was before it was shown another way, by its id and layout. */
  before: Map<string, Obj>
  /** The draft that can be asked for values. */
  shown: string | null
}

const STEPS = ['Sample', 'Content', 'Layout', 'Details', 'Save'] as const

interface Past {
  items: Obj[]
  at: number
  key: string | undefined
}

export function Builder(props: {
  session: number
  start: Building
  views: ViewsAnswer
  textScale: number
  settings: Settings
  onSetting: (name: string, value: unknown) => void
  chosen: Chosen | null
  onChoose: (chosen: Chosen | null) => void
  onClose: () => void
  /** The view was saved, and perhaps its folder should use it. */
  onSaved: (view: string, forFolder: boolean) => void
}) {
  const { session } = props
  const [from, setFrom] = useState(props.start)
  const [draft, setDraft] = useState<Draft | null>(null)
  const [past, setPast] = useState<Past>({ items: [], at: 0, key: undefined })
  const [step, setStep] = useState(props.start.add ? 1 : 0)
  const [checked, setChecked] = useState<(Checked & { of: Obj }) | null>(null)
  const [shown, setShown] = useState<string | null>(null)
  const [problem, setProblem] = useState<Problem | null>(null)
  const [side, setSide] = useState<'edit' | 'preview'>('edit')
  const [asking, setAsking] = useState<(() => void) | null>(null)
  const heading = useRef<HTMLHeadingElement>(null)
  const [before] = useState(() => new Map<string, Obj>())
  const asked = useRef(0)
  const answered = useRef(0)
  const editor = useRef<HTMLDivElement>(null)
  useKeptFocus(editor)
  useEffect(() => heading.current?.focus(), [])
  const view = past.items[past.at] ?? null
  // After many changes the first version is gone, and undo does not reach it.
  const changed = view !== null && view !== draft?.view

  useEffect(() => {
    let stop = false
    setProblem(null)
    call<Draft>('draft', { session, ...from })
      .then((found) => {
        if (stop) return
        setDraft(found)
        before.clear()
        setPast({ items: [found.view], at: 0, key: undefined })
      })
      .catch((error) => !stop && setProblem(asProblem(error)))
    return () => {
      stop = true
    }
  }, [before, from, session])

  // Every change is checked and shown, once typing pauses.
  const base = draft?.base ?? null
  useEffect(() => {
    if (!view) return
    let stop = false
    const timer = setTimeout(
      () => {
        const mine = ++asked.current
        call<Checked>('draftShow', { session, view, base })
          .then((found) => {
            // The last one without mistakes is shown, also when the view was
            // changed again before the answer came.
            if (found.id && mine > answered.current) {
              answered.current = mine
              setShown(found.id)
            }
            if (!stop) setChecked({ ...found, of: view })
          })
          .catch((error) => !stop && setProblem(asProblem(error)))
      },
      changed ? 250 : 0,
    )
    return () => {
      stop = true
      clearTimeout(timer)
    }
  }, [base, changed, session, view])

  const change = useCallback((to: Obj | ((now: Obj) => Obj), key?: string) => {
    setPast((p) => {
      const now = p.items[p.at]
      if (!now) return p
      const next = typeof to === 'function' ? to(now) : to
      const same = key !== undefined && key === p.key && p.at > 0 && p.at === p.items.length - 1
      const kept = p.items.slice(Math.max(0, p.at - 100), same ? p.at : p.at + 1)
      return { items: [...kept, next], at: kept.length, key }
    })
  }, [])
  const travel = (by: number) => setPast((p) => ({ ...p, at: p.at + by, key: undefined }))

  const go = (to: number) => {
    setStep(to)
    setSide('edit')
    // The heading of the new step, once it is there.
    setTimeout(() => heading.current?.focus())
  }
  const leave = (then: () => void) => (changed ? setAsking(() => then) : then())

  const answer = useAnswer<ViewAnswer>('view', shown ? { session, view: shown } : null)
  const mistakes = checked?.errors ?? []
  const name = view ? text(object(view.metadata).name) : ''
  const stepProps = draft && view && past.items[0] ? { session, draft, start: draft.view, view, change, shown, before } : null

  return (
    <div className="builder" data-side={side}>
      <header className="builder-head">
        <nav aria-label="Steps">
          <ol className="steps">
            {STEPS.map((label, i) => (
              <li key={label}>
                <button type="button" aria-current={i === step ? 'step' : undefined} onClick={() => go(i)}>
                  {`${i + 1} ${label}`}
                </button>
              </li>
            ))}
          </ol>
        </nav>
        <div className="builder-tools">
          <IconButton label="Undo" disabled={past.at === 0} onClick={() => travel(-1)}>
            <ArrowCounterClockwiseIcon aria-hidden />
          </IconButton>
          <IconButton label="Redo" disabled={past.at >= past.items.length - 1} onClick={() => travel(1)}>
            <ArrowClockwiseIcon aria-hidden />
          </IconButton>
          <button
            type="button"
            className="button small side-switch"
            onClick={() => setSide(side === 'edit' ? 'preview' : 'edit')}
          >
            {side === 'edit' ? 'Show preview' : 'Back to editing'}
          </button>
          <IconButton label="Close without saving" onClick={() => leave(props.onClose)}>
            <XIcon aria-hidden />
          </IconButton>
        </div>
      </header>

      <div className="builder-body">
        <div className="builder-edit" ref={editor}>
          <h2 tabIndex={-1} ref={heading}>{`Step ${step + 1} of 5: ${STEPS[step] ?? ''}`}</h2>
          {problem && <FailurePanel title="Cannot make a view" code={problem.code} detail={problem.detail} />}
          {!stepProps && !problem && <p role="status">Looking at the file...</p>}
          {stepProps && step === 0 && (
            <SampleStep
              {...stepProps}
              views={props.views}
              from={from}
              onFrom={(next) => leave(() => setFrom(next))}
            />
          )}
          {stepProps && step === 1 && <ContentStep {...stepProps} />}
          {stepProps && step === 2 && <LayoutStep {...stepProps} />}
          {stepProps && step === 3 && <DetailsStep {...stepProps} />}
          {stepProps && step === 4 && (
            <SaveStep
              {...stepProps}
              checked={checked}
              waiting={checked?.of !== view}
              used={props.views.all.map((v) => v.id)}
              canBind={props.views.canBind}
              onSaved={props.onSaved}
            />
          )}
        </div>

        <section className="builder-preview" aria-label="Preview">
          <p className="preview-note quiet">
            {mistakes.length > 0
              ? 'Preview, as it was before the last change'
              : `Preview${name ? ` of ${name}` : ''}, with the data of this file`}
          </p>
          {answer.problem && (
            <FailurePanel title="Cannot show the preview" code={answer.problem.code} detail={answer.problem.detail} />
          )}
          {answer.value && (
            <DocumentView
              session={session}
              view={answer.value}
              textScale={props.textScale}
              asTables={props.settings.ui.chartsAsTables}
              exports={{ ...props.settings.export, enabled: false }}
              onAsTables={(on) => props.onSetting('ui.chartsAsTables', on)}
              chosen={props.chosen}
              onChoose={props.onChoose}
            />
          )}
        </section>
      </div>

      <footer className="builder-foot">
        <div role="status" className="builder-state">
          {view && mistakes.length > 0 && (
            <Status tone="warning">
              {`${count(mistakes.length, 'thing')} to correct: ${mistakeWords(view, mistakes[0])}`}
            </Status>
          )}
        </div>
        <button type="button" className="button" disabled={step === 0} onClick={() => go(step - 1)}>
          Back
        </button>
        {step < 4 && (
          <button type="button" className="button primary" onClick={() => go(step + 1)}>
            {`Next: ${STEPS[step + 1] ?? ''}`}
          </button>
        )}
      </footer>

      {asking && (
        <Dialog
          title="Leave these changes?"
          onClose={() => setAsking(null)}
          footer={
            <>
              <button type="button" className="button" onClick={() => setAsking(null)}>
                Keep editing
              </button>
              <button
                type="button"
                className="button danger"
                onClick={() => {
                  setAsking(null)
                  asking()
                }}
              >
                Discard changes
              </button>
            </>
          }
        >
          <p>The view has not been saved. What you changed will be lost.</p>
        </Dialog>
      )}
    </div>
  )
}

export function mistakeWords(view: Obj, mistake: Mistake | undefined): string {
  if (!mistake) return ''
  const where = whereWords(view, mistake.at)
  return where ? `${where}: ${mistake.message}` : mistake.message
}

/** Change one value of the part of a view that says what it is. */
export function withAbout(view: Obj, name: string, value: string): Obj {
  return edit(view, (v) => {
    v.metadata = { ...object(v.metadata), [name]: value }
  })
}
