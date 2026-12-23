// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { createContext } from 'react'

/** Where links in the open document can lead. */
export interface Links {
  session: number
  /** Show an item of this document in the outline. */
  showAddress: (address: string) => void
  /** Show another file of the same library. */
  showFile: (library: string, path: string) => void
}

export const LinksContext = createContext<Links | null>(null)
