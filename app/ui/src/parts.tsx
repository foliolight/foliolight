// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode, type Ref, type RefObject } from 'react'
import { failureText } from './words'
import {
  CheckCircleIcon,
  CircleHalfIcon,
  CloudIcon,
  CopyIcon,
  InfoIcon,
  QuestionIcon,
  WarningIcon,
  XCircleIcon,
  XIcon,
} from './icons'

export type Tone = 'info' | 'warning' | 'danger' | 'matches' | 'lookslike' | 'neutral' | 'cloud'

const TONES = {
  info: InfoIcon,
  warning: WarningIcon,
  danger: XCircleIcon,
  matches: CheckCircleIcon,
  lookslike: CircleHalfIcon,
  neutral: QuestionIcon,
  cloud: CloudIcon,
}

/** A status: always an icon and words, never color alone. */
export function Status(props: { tone: Tone; children: ReactNode }) {
  const Icon = TONES[props.tone]
  return (
    <p className={`status status-${props.tone}`}>
      <Icon weight="fill" aria-hidden />
      <span>{props.children}</span>
    </p>
  )
}

export function Notice(props: {
  tone: Tone
  title: string
  children?: ReactNode
  actions?: ReactNode
  onDismiss?: (() => void) | undefined
  /** On one line where it fits, for what is good to know and no more. */
  compact?: boolean
}) {
  const Icon = TONES[props.tone]
  const id = useId()
  return (
    <section className={`notice notice-${props.tone}${props.compact ? ' compact' : ''}`} aria-labelledby={id}>
      <Icon className="notice-icon" weight="fill" aria-hidden />
      <div className="notice-body">
        <h2 id={id}>{props.title}</h2>
        {props.children}
        {props.actions && <div className="actions">{props.actions}</div>}
      </div>
      {props.onDismiss && (
        <IconButton small={props.compact ?? false} label="Dismiss" onClick={props.onDismiss}>
          <XIcon aria-hidden />
        </IconButton>
      )}
    </section>
  )
}

/** A failure in plain words, with the details for whoever can help. */
export function FailurePanel(props: {
  title: string
  code: string
  detail?: string | undefined
  actions?: ReactNode
  onDismiss?: (() => void) | undefined
}) {
  const { what, next } = failureText(props.code)
  const technical = [props.code, props.detail].filter(Boolean).join(': ')
  return (
    <Notice
      tone="danger"
      title={props.title}
      onDismiss={props.onDismiss}
      actions={
        <>
          {props.actions}
          <CopyButton text={technical} label="Copy technical details" />
        </>
      }
    >
      <p>{what}</p>
      <p>{next}</p>
    </Notice>
  )
}

export function IconButton(props: {
  label: string
  onClick: () => void
  children: ReactNode
  pressed?: boolean
  expanded?: boolean
  disabled?: boolean
  small?: boolean
  ref?: Ref<HTMLButtonElement>
}) {
  return (
    <button
      ref={props.ref}
      type="button"
      className={`icon-button${props.small ? ' small' : ''}`}
      aria-label={props.label}
      title={props.label}
      aria-pressed={props.pressed}
      aria-expanded={props.expanded}
      disabled={props.disabled}
      onClick={props.onClick}
    >
      {props.children}
    </button>
  )
}

export function CopyButton(props: {
  text: string
  label: string
  small?: boolean
  disabled?: boolean
  /** Only the icon, until it says how it went. */
  bare?: boolean
}) {
  const [state, setState] = useState<'idle' | 'copied' | 'failed'>('idle')
  useEffect(() => {
    if (state === 'idle') return
    const timer = setTimeout(() => setState('idle'), 2000)
    return () => clearTimeout(timer)
  }, [state])
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(props.text)
      setState('copied')
    } catch {
      setState('failed')
    }
  }
  const words = { idle: props.label, copied: 'Copied', failed: 'Could not copy' }
  return (
    <button
      type="button"
      className={`button${props.small ? ' small' : ''}${props.bare ? ' bare' : ''}`}
      title={props.bare ? props.label : undefined}
      disabled={props.disabled}
      onClick={copy}
    >
      <CopyIcon aria-hidden />
      <span aria-live="polite" className={props.bare && state === 'idle' ? 'sr-only' : undefined}>
        {words[state]}
      </span>
    </button>
  )
}

const CONTROLS = 'button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), a[href]'

/**
 * When the control in use goes away, go on from the one that took its place.
 * Without this the keyboard starts again at the top of the window.
 */
export function useKeptFocus(area: RefObject<HTMLElement | null>) {
  useEffect(() => {
    const element = area.current
    if (!element) return
    const controls = () => [...element.querySelectorAll<HTMLElement>(CONTROLS)]
    let last: { control: HTMLElement; at: number } | null = null
    const note = (event: FocusEvent) => {
      const control = event.target as HTMLElement
      const at = controls().indexOf(control)
      last = at < 0 ? null : { control, at }
    }
    const watch = new MutationObserver(() => {
      if (!last) return
      if (last.control.isConnected) {
        last.at = Math.max(0, controls().indexOf(last.control))
      } else if (document.activeElement === document.body) {
        const all = controls()
        all[Math.min(last.at, all.length - 1)]?.focus()
      }
    })
    element.addEventListener('focusin', note)
    watch.observe(element, { childList: true, subtree: true })
    return () => {
      element.removeEventListener('focusin', note)
      watch.disconnect()
    }
  }, [area])
}

/** Something that is asked about once more before it is done. */
export function AskFirst(props: {
  /** The button that starts it. */
  children: ReactNode
  /** What it is about, for the names of the buttons. */
  name: string
  /** When the first button says more than the verb. */
  start?: string
  verb: string
  question: string
  onYes: () => void
}) {
  const [asking, setAsking] = useState(false)
  const asked = useRef(false)
  const keep = useRef<HTMLButtonElement>(null)
  const start = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    // The button that was used is gone, so go on from the one in its place.
    if (asking) keep.current?.focus()
    else if (asked.current) start.current?.focus()
    asked.current = asking
  }, [asking])
  return asking ? (
    <div className="actions">
      <p>{props.question}</p>
      <button
        type="button"
        className="button danger"
        aria-label={`${props.verb} ${props.name} now`}
        onClick={props.onYes}
      >
        {props.verb}
      </button>
      <button
        ref={keep}
        type="button"
        className="button"
        aria-label={`Keep ${props.name}`}
        onClick={() => setAsking(false)}
      >
        Keep
      </button>
    </div>
  ) : (
    <button
      ref={start}
      type="button"
      className="button small"
      aria-label={`${props.start ?? props.verb} ${props.name}`}
      onClick={() => setAsking(true)}
    >
      {props.children}
    </button>
  )
}

/** A modal dialog. The browser keeps the focus inside and gives it back. */
export function Dialog(props: {
  title: string
  onClose: () => void
  children: ReactNode
  footer?: ReactNode
  wide?: boolean
  /** Most of the window. The parts inside scroll by themselves. */
  large?: boolean
}) {
  const ref = useRef<HTMLDialogElement>(null)
  const body = useRef<HTMLDivElement>(null)
  const id = useId()
  useKeptFocus(body)
  // Closed while it is still in the page, so that focus goes back to what
  // opened it. An ordinary effect is cleaned up too late for that.
  useLayoutEffect(() => {
    const dialog = ref.current
    dialog?.showModal()
    return () => dialog?.close()
  }, [])
  return (
    <dialog
      ref={ref}
      className={`dialog${props.wide ? ' wide' : ''}${props.large ? ' large' : ''}`}
      aria-labelledby={id}
      onCancel={(event) => {
        // Not when it comes from a dialog opened inside this one.
        if (event.target !== event.currentTarget) return
        event.preventDefault()
        props.onClose()
      }}
    >
      <header>
        <h2 id={id}>{props.title}</h2>
        <IconButton label="Close" onClick={props.onClose}>
          <XIcon aria-hidden />
        </IconButton>
      </header>
      <div className="dialog-body" ref={body}>{props.children}</div>
      {props.footer && <footer className="actions">{props.footer}</footer>}
    </dialog>
  )
}

export interface MenuItem {
  label: string
  run: () => void
  disabled?: boolean
}

/** A context menu at a point. Esc and clicking elsewhere close it. */
export function Menu(props: {
  label: string
  at: { x: number; y: number }
  items: MenuItem[]
  onClose: () => void
  /** The button that opens and closes it. A press there is not one elsewhere. */
  button?: RefObject<HTMLButtonElement | null>
}) {
  const ref = useRef<HTMLDivElement>(null)
  const { onClose, at, button } = props
  useEffect(() => {
    const menu = ref.current
    if (!menu) return
    const before = document.activeElement
    const box = menu.getBoundingClientRect()
    menu.style.left = `${Math.max(8, Math.min(at.x, window.innerWidth - box.width - 8))}px`
    menu.style.top = `${Math.max(8, Math.min(at.y, window.innerHeight - box.height - 8))}px`
    menu.querySelector<HTMLElement>('[role=menuitem]:not(:disabled)')?.focus()
    const outside = (event: PointerEvent) => {
      const target = event.target as globalThis.Node
      if (!menu.contains(target) && !button?.current?.contains(target)) onClose()
    }
    document.addEventListener('pointerdown', outside)
    return () => {
      document.removeEventListener('pointerdown', outside)
      if (before instanceof HTMLElement) before.focus()
    }
  }, [at.x, at.y, button, onClose])
  const onKeyDown = (event: React.KeyboardEvent) => {
    const all = [...(ref.current?.querySelectorAll<HTMLElement>('[role=menuitem]') ?? [])]
    const items = all.filter((item) => !item.matches(':disabled'))
    const now = items.indexOf(document.activeElement as HTMLElement)
    const go: Record<string, number> = {
      ArrowDown: (now + 1) % items.length,
      ArrowUp: (now - 1 + items.length) % items.length,
      Home: 0,
      End: items.length - 1,
    }
    if (event.key === 'Escape' || event.key === 'Tab') onClose()
    else if (event.key in go) items[go[event.key] ?? 0]?.focus()
    else return
    event.preventDefault()
    event.stopPropagation()
  }
  return (
    <div
      ref={ref}
      className="menu"
      role="menu"
      tabIndex={-1}
      aria-label={props.label}
      onKeyDown={onKeyDown}
    >
      {props.items.map((item) => (
        <button
          key={item.label}
          type="button"
          role="menuitem"
          tabIndex={-1}
          disabled={item.disabled}
          onClick={() => {
            onClose()
            item.run()
          }}
        >
          {item.label}
        </button>
      ))}
    </div>
  )
}
