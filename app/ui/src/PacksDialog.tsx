// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useEffect, useRef, useState } from 'react'
import { asProblem, call } from './api'
import { FolderOpenIcon, LockIcon, PlusIcon, TrashIcon } from './icons'
import { Markdown } from './Markdown'
import { Dialog, Status, type Tone } from './parts'
import { useAnswer } from './useAnswer'
import { failureText } from './words'

interface Pack {
  id: string
  name: string
  version: string
  description: string
  /** What the pack says. Nothing vouches for this. */
  publisher: string
  views: string[]
  active: boolean
}

interface Outside extends Pack {
  trust: 'signed' | 'pinned' | 'unsigned'
  reason: 'signed' | 'approved' | 'no-signature' | 'unknown-key' | 'revoked-key'
  readme: string | null
  /** The name that keys are trusted for. */
  namespace: string
  sha256sums: string
}

type Listed = { folder: string; installed: boolean; active: boolean; note: string | null } & (
  | Outside
  | { id?: undefined; changed: boolean; mistakes: { at: string; message: string }[] }
)

interface Packs {
  bundled: Pack[]
  packs: Listed[]
  folders: { path: string; reachable: boolean }[]
  foldersLocked: boolean
  unsignedAllowed: boolean
}

/** Who vouches for a pack, in words. */
function trustText(pack: Outside): [Tone, string] {
  switch (pack.reason) {
    case 'signed':
      return ['matches', `Verified: ${pack.namespace}`]
    case 'approved':
      return ['matches', 'Approved by its hash']
    case 'revoked-key':
      return ['danger', 'Signed with a key that is no longer trusted']
    case 'unknown-key':
      return ['warning', 'It has a signature, but not by a key trusted here for this publisher']
    case 'no-signature':
      return ['warning', 'Not signed. Nothing shows who made it']
  }
}

function About({ pack }: { pack: Outside }) {
  return (
    <>
      <p className="quiet">{`${pack.id}, version ${pack.version}. It says it is from ${pack.publisher}`}</p>
      <Status tone={trustText(pack)[0]}>{trustText(pack)[1]}</Status>
      {pack.description && <p>{pack.description}</p>}
      <p className="quiet">{`Views: ${pack.views.join(', ')}`}</p>
      {pack.readme && (
        <details>
          <summary>Notes from the publisher</summary>
          <Markdown text={pack.readme} />
        </details>
      )}
    </>
  )
}

/** The question before a pack is copied to this computer. */
function Offer(props: {
  pack: Outside
  unsignedAllowed: boolean
  onInstall: (allowUnsigned: boolean) => void
  onClose: () => void
}) {
  const { pack } = props
  const heading = useRef<HTMLHeadingElement>(null)
  useEffect(() => heading.current?.focus(), [])
  const unsigned = pack.trust === 'unsigned'
  const refused = pack.reason === 'revoked-key' || (unsigned && !props.unsignedAllowed)
  return (
    <section className="offer" aria-label="Pack to install">
      <h3 ref={heading} tabIndex={-1}>
        {pack.name}
      </h3>
      <About pack={pack} />
      {refused ? (
        <p>
          {pack.reason === 'revoked-key'
            ? 'Ask the publisher for a pack signed with a new key.'
            : 'Your organization allows only signed or approved packs.'}
        </p>
      ) : (
        unsigned && (
          <p>
            Packs hold only descriptions of views, never programs. A wrong one can still show a file in a
            misleading way. Install it only if you know where it came from.
          </p>
        )
      )}
      <div className="actions">
        {!refused && (
          <button
            type="button"
            className={unsigned ? 'button' : 'button primary'}
            onClick={() => props.onInstall(unsigned)}
          >
            {unsigned ? 'Install anyway' : 'Install'}
          </button>
        )}
        <button type="button" className="button" onClick={props.onClose}>
          {refused ? 'Close' : 'Do not install'}
        </button>
      </div>
    </section>
  )
}

function Row(props: { pack: Listed; onInstall: () => void; onRemove: () => void }) {
  const { pack } = props
  const [asking, setAsking] = useState(false)
  const asked = useRef(false)
  const keep = useRef<HTMLButtonElement>(null)
  const remove = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    // The button that was used is gone, so go on from the one in its place.
    if (asking) keep.current?.focus()
    else if (asked.current) remove.current?.focus()
    asked.current = asking
  }, [asking])
  if (pack.id === undefined) {
    const first = pack.mistakes[0]
    return (
      <li>
        <Status tone="danger">
          {pack.changed
            ? 'A pack was changed after it was made, so it is not used'
            : 'A pack has mistakes, so it is not used'}
        </Status>
        <p className="quiet path">{pack.folder}</p>
        {first && <p className="quiet">{`${first.at ? `${first.at}: ` : ''}${first.message}`}</p>}
      </li>
    )
  }
  return (
    <li>
      <h3>{pack.name}</h3>
      <About pack={pack} />
      <p className="quiet">{pack.installed ? 'On this computer' : 'In a shared folder'}</p>
      {pack.note && <Status tone="info">{`Not in use. ${pack.note}`}</Status>}
      {asking ? (
        <div className="actions">
          <p>Remove this pack? Files it was used for go back to other views or the outline.</p>
          <button
            type="button"
            className="button danger"
            aria-label={`Remove ${pack.name} ${pack.version} now`}
            onClick={props.onRemove}
          >
            Remove
          </button>
          <button
            ref={keep}
            type="button"
            className="button"
            aria-label={`Keep ${pack.name} ${pack.version}`}
            onClick={() => setAsking(false)}
          >
            Keep
          </button>
        </div>
      ) : pack.installed ? (
        <button
          ref={remove}
          type="button"
          className="button small"
          aria-label={`Remove ${pack.name} ${pack.version}`}
          onClick={() => setAsking(true)}
        >
          <TrashIcon aria-hidden />
          Remove
        </button>
      ) : (
        <button
          type="button"
          className="button small"
          aria-label={`Install ${pack.name} ${pack.version}`}
          onClick={props.onInstall}
        >
          Install
        </button>
      )}
    </li>
  )
}

/** The packs in the program, on this computer and in shared folders. */
export function PacksDialog(props: {
  locked: (name: string) => boolean
  onChange: () => Promise<void>
  onClose: () => void
}) {
  const [again, setAgain] = useState(0)
  const [offer, setOffer] = useState<Outside | null>(null)
  const [error, setError] = useState<[string, string] | null>(null)
  const [done, setDone] = useState('')
  const { value, problem } = useAnswer<Packs>('packs', { again })
  const add = useRef<HTMLButtonElement>(null)

  /** Do one thing, then show what is there now. */
  const run = async <T,>(command: string, args: object, said: (answer: T) => string): Promise<T | null> => {
    setDone('')
    try {
      const answer = await call<T>(command, args)
      setError(null)
      const text = said(answer)
      if (text) {
        await props.onChange()
        setAgain((n) => n + 1)
        setDone(text)
      }
      return answer
    } catch (failure) {
      const { code, detail } = asProblem(failure)
      const { what, next } = failureText(code)
      setError([`${what} ${next}`, detail ?? ''])
      return null
    }
  }
  const looked = useRef(0)
  const look = async (args: object) => {
    const mine = ++looked.current
    setOffer(null)
    const found = await run<Outside>('packLook', args, () => '')
    // A slow folder may answer after another pack was asked for.
    if (mine === looked.current) setOffer(found)
  }
  const close = () => {
    setOffer(null)
    add.current?.focus()
  }

  return (
    <Dialog
      title="View packs"
      wide
      onClose={props.onClose}
      footer={
        <button type="button" className="button primary" onClick={props.onClose}>
          Done
        </button>
      }
    >
      <p>
        A pack is a set of views someone made. Foliolight uses them to show files it would otherwise show as
        an outline.
      </p>
      <div role="alert">
        {error && (
          <Status tone="danger">
            {error[0]}
            {error[1] && <span className="quiet">{` (${error[1]})`}</span>}
          </Status>
        )}
        {problem && <Status tone="danger">{failureText(problem.code).what}</Status>}
      </div>
      <div role="status">{done && <Status tone="matches">{done}</Status>}</div>
      {offer && (
        <Offer
          key={`${offer.id} ${offer.version}`}
          pack={offer}
          unsignedAllowed={value?.unsignedAllowed ?? false}
          onClose={close}
          onInstall={(allowUnsigned) =>
            void run('packInstall', { allowUnsigned, sha256sums: offer.sha256sums }, () => `${offer.name} is installed.`).then(close)
          }
        />
      )}
      <div className="actions">
        <button ref={add} type="button" className="button" onClick={() => void look({})}>
          <PlusIcon aria-hidden />
          Add a pack from a folder…
        </button>
      </div>

      {value && (
        <>
          <fieldset>
            <legend>Part of Foliolight</legend>
            <ul className="libraries">
              {value.bundled.map((pack) => {
                const name = `bundledPacks.${pack.id}.enabled`
                return (
                  <li key={pack.id}>
                    <label>
                      <input
                        type="checkbox"
                        checked={pack.active}
                        disabled={props.locked(name)}
                        onChange={() =>
                          void run(
                            'changeSettings',
                            { [name]: !pack.active },
                            () => `${pack.name}: ${pack.active ? 'off' : 'on'}.`,
                          )
                        }
                      />
                      {pack.name}
                    </label>
                    <p className="quiet">{pack.description}</p>
                    {props.locked(name) && (
                      <p className="quiet with-icon">
                        <LockIcon aria-hidden />
                        Managed by your organization
                      </p>
                    )}
                  </li>
                )
              })}
            </ul>
          </fieldset>
          {value.packs.length > 0 && (
            <fieldset>
              <legend>From others</legend>
              <ul className="libraries">
                {value.packs.map((pack) => (
                  <Row
                    key={pack.folder}
                    pack={pack}
                    onInstall={() => void look({ pack: { sha256sums: (pack as Outside).sha256sums } })}
                    onRemove={() =>
                      void run(
                        'packRemove',
                        { id: pack.id, version: (pack as Outside).version },
                        () => `${(pack as Outside).name} was removed.`,
                      ).then(close)
                    }
                  />
                ))}
              </ul>
            </fieldset>
          )}
          <fieldset disabled={value.foldersLocked}>
            <legend>Shared folders</legend>
            <p className="quiet">
              Foliolight looks for packs in these folders, for example one your team shares. It never changes
              them.
            </p>
            {value.folders.length > 0 && (
              <ul className="libraries">
                {value.folders.map((folder) => (
                  <li key={folder.path}>
                    <p className="path">{folder.path}</p>
                    {!folder.reachable && <Status tone="warning">This folder cannot be reached right now</Status>}
                    <button
                      type="button"
                      className="button small"
                      aria-label={`Stop looking in ${folder.path}`}
                      onClick={() =>
                        void run('packFolderRemove', { path: folder.path }, () => 'Foliolight no longer looks there.').then(close)
                      }
                    >
                      Stop looking in it
                    </button>
                  </li>
                ))}
              </ul>
            )}
            <button
              type="button"
              className="button"
              onClick={() => void run('packFolderAdd', {}, (added: object | null) => (added ? 'The folder was added.' : ''))}
            >
              <FolderOpenIcon aria-hidden />
              Add a shared folder…
            </button>
            {value.foldersLocked && (
              <p className="quiet with-icon">
                <LockIcon aria-hidden />
                Managed by your organization
              </p>
            )}
          </fieldset>
        </>
      )}
    </Dialog>
  )
}
