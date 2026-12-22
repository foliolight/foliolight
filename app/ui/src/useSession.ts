// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useEffect, useState } from 'react'
import { asProblem, call, type Problem } from './api'
import type { Place, Status } from './types'

export interface Opened {
  status: Status | null
  problem: Problem | null
}

/**
 * Open a file and keep its status current. The file is closed again when
 * another one is opened. `again` reopens the same file.
 */
export function useSession(place: Place, download: boolean, again: number): Opened {
  const [opened, setOpened] = useState<Opened>({ status: null, problem: null })
  const { library, path } = place
  useEffect(() => {
    let stop = false
    let session: number | null = null
    let timer = 0
    setOpened({ status: null, problem: null })
    const close = () => {
      if (session !== null) void call('close', { session }).catch(() => undefined)
    }
    const follow = async () => {
      try {
        const status = await call<Status>('status', { session })
        if (stop) return
        setOpened({ status, problem: null })
        // Once everything is read, only watch for the file changing.
        timer = window.setTimeout(follow, status.finished ? 5000 : 250)
      } catch {
        if (!stop) timer = window.setTimeout(follow, 5000)
      }
    }
    const open = async () => {
      try {
        const status = await call<Status>('open', { library, path, download })
        session = status.session
        if (stop) close()
        else {
          setOpened({ status, problem: null })
          timer = window.setTimeout(follow, status.finished ? 5000 : 100)
        }
      } catch (error) {
        if (!stop) setOpened({ status: null, problem: asProblem(error) })
      }
    }
    void open()
    return () => {
      stop = true
      window.clearTimeout(timer)
      close()
    }
  }, [library, path, download, again])
  return opened
}
