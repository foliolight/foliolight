// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useCallback, useEffect, useState } from 'react'
import { asProblem, call } from './api'
import { Notice, Status } from './parts'
import type { About } from './types'
import { failureText } from './words'

export interface Update {
  state: 'off' | 'waiting' | 'current' | 'available' | 'failed'
  /** The newer version, when there is one. */
  version?: string | null
  /** In seconds since 1970. */
  checkedAt?: number | null
  problem?: string | null
  page: string
}

const isLocked = (about: About) => about.locked.some((l) => l === 'updates' || l === 'updates.check')

/** What is known about a newer version. The service asks at most once a day. */
export function useUpdates(on: boolean) {
  const [update, setUpdate] = useState<Update | null>(null)
  const [checking, setChecking] = useState(false)
  const check = useCallback(async (now: boolean) => {
    setChecking(true)
    // It never gets in the way: when it fails, Settings says so.
    const found = await call<Update>('updateCheck', { now }).catch(() => null)
    setUpdate(found)
    setChecking(false)
  }, [])
  useEffect(() => {
    if (on) void Promise.resolve().then(() => check(false))
  }, [check, on])
  return { update: on ? update : null, checking, check }
}

export type Updates = ReturnType<typeof useUpdates>

/** Asks once whether to check, and says when there is a newer version. */
export function UpdateNotices(props: {
  about: About
  update: Update | null
  onSetting: (changes: Record<string, unknown>) => Promise<void>
}) {
  const { about, update, onSetting } = props
  const [later, setLater] = useState<string | null>(null)
  const [problem, setProblem] = useState('')
  const { check, asked } = about.settings.updates
  if (!check && !asked && !isLocked(about)) {
    return (
      <div className="notices">
        <Notice
          tone="info"
          title="Check for new versions of Foliolight?"
          actions={
            <>
              <button
                type="button"
                className="button"
                onClick={() => void onSetting({ 'updates.check': true, 'updates.asked': true })}
              >
                Check once a day
              </button>
              <button type="button" className="button" onClick={() => void onSetting({ 'updates.asked': true })}>
                Do not check
              </button>
            </>
          }
        >
          <p>
            It asks github.com for the newest version number, much like opening a web page. Nothing about your files is
            sent, and nothing is installed. You can change this in Settings.
          </p>
        </Notice>
      </div>
    )
  }
  if (update?.state !== 'available' || !update.version || later === update.version) return null
  return (
    <div className="notices">
      <Notice
        tone="info"
        title={`Foliolight ${update.version} is available`}
        actions={
          <>
            <button
              type="button"
              className="button primary"
              onClick={() => {
                setProblem('')
                call('updatePage').catch((error) => setProblem(failureText(asProblem(error).code).what))
              }}
            >
              Open the download page
            </button>
            <button type="button" className="button" onClick={() => setLater(update.version ?? null)}>
              Remind me later
            </button>
          </>
        }
      >
        <p>{`You have ${about.version}. The page opens in your browser: ${update.page}`}</p>
        {problem && <Status tone="danger">{problem}</Status>}
      </Notice>
    </div>
  )
}

function told(update: Update | null, checking: boolean, version: string): string {
  if (checking) return 'Checking for a newer version...'
  if (!update) return 'No check has been made yet.'
  const when = update.checkedAt != null ? new Date(update.checkedAt * 1000).toLocaleString() : null
  if (update.state === 'available') return `Foliolight ${update.version} is available. You have ${version}.`
  if (update.state === 'current') return `Foliolight ${version} is up to date. Checked ${when}.`
  if (update.state === 'failed') {
    const why = failureText(update.problem ?? '').what
    return `${why} Foliolight works normally.${when ? ` Last answer: ${when}.` : ''}`
  }
  return 'No check has been made yet.'
}

/** The part of Settings about updates. */
export function UpdateSettings(props: {
  about: About
  update: Update | null
  checking: boolean
  onCheck: () => void
  onChange: (on: boolean) => void
  locked: React.ReactNode
}) {
  const { about, update, checking } = props
  const on = about.settings.updates.check
  return (
    <fieldset>
      <legend>Updates</legend>
      <label>
        <input
          type="checkbox"
          checked={on}
          disabled={isLocked(about)}
          onChange={(event) => props.onChange(event.target.checked)}
        />
        Check for new versions once a day
      </label>
      <p className="quiet">
        Asks github.com for the newest version number, much like opening a web page. Nothing about your files is sent, and
        nothing is installed.
      </p>
      {on && (
        <>
          <p role="status">{told(update, checking, about.version)}</p>
          <div className="actions">
            <button type="button" className="button small" disabled={checking} onClick={props.onCheck}>
              Check now
            </button>
            {update?.state === 'available' && (
              <button type="button" className="button small" onClick={() => void call('updatePage').catch(() => null)}>
                Open the download page
              </button>
            )}
          </div>
        </>
      )}
      {isLocked(about) && props.locked}
    </fieldset>
  )
}
