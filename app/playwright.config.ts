// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { defineConfig } from '@playwright/test'

export default defineConfig({
  testDir: 'e2e',
  globalSetup: './e2e/dates.ts',
  outputDir: 'test-results',
  fullyParallel: true,
  workers: 4,
  reporter: 'line',
  timeout: 30_000,
  expect: { timeout: 7_000 },
  use: { browserName: 'chromium', viewport: { width: 1440, height: 900 } },
})
