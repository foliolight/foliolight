// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { expect, test } from './app'

const PAGE = 'https://github.com/foliolight/foliolight/releases/latest'

for (const [width, height, scale, theme] of [
  [1440, 900, 100, 'light'],
  [960, 640, 160, 'dark'],
] as const) {
  // The bridge answers in place of GitHub, and always has a newer version.
  test(`a newer version is looked for only after a yes (${width} ${scale} ${theme})`, async ({ app, page }) => {
    await page.setViewportSize({ width, height })
    const look = async (name: string) => {
      await app.checkAccessible()
      await app.checkFit()
      if (process.env.LOOK) await page.screenshot({ path: `test-results/look/updates-${width}-${name}.png` })
    }
    const asked: string[] = []
    page.on('request', (request) => {
      if (request.url().endsWith('/call/updateCheck')) asked.push(request.url())
    })
    await app.call('changeSettings', {
      'updates.asked': false,
      'network.proxy': 'none',
      'ui.theme': theme,
      'ui.textScale': scale,
    })
    await page.goto(app.url)
    await expect(page.getByRole('heading', { name: 'Check for new versions of Foliolight?' })).toBeVisible()
    await look('question')
    expect(asked).toEqual([])
    await page.getByRole('button', { name: 'Check once a day' }).click()

    await expect(page.getByRole('heading', { name: 'Foliolight 99.0.0 is available' })).toBeVisible()
    await look('available')
    await page.getByRole('button', { name: 'Open the download page' }).click()
    await expect.poll(async () => (await app.host()).opened).toEqual([PAGE])
    await page.getByRole('button', { name: 'Remind me later' }).click()
    await expect(page.getByRole('heading', { name: /is available/ })).toHaveCount(0)

    await page.getByRole('button', { name: 'Settings' }).click()
    const settings = page.getByRole('dialog', { name: 'Settings' })
    await expect(settings.getByText(/Foliolight 99\.0\.0 is available\. You have/)).toBeVisible()
    await settings.getByRole('button', { name: 'Check now' }).scrollIntoViewIfNeeded()
    await look('settings')
    await settings.getByRole('button', { name: 'Check now' }).click()
    await expect(settings.getByRole('button', { name: 'Check now' })).toBeEnabled()
    await settings.getByRole('checkbox', { name: 'Check for new versions once a day' }).click()
    await expect(settings.getByRole('checkbox', { name: 'Check for new versions once a day' })).not.toBeChecked()
    await expect(settings.getByRole('button', { name: 'Check now' })).toHaveCount(0)
  })
}

test('an answer given in Settings counts too', async ({ app, page }) => {
  await app.call('changeSettings', { 'updates.asked': false, 'network.proxy': 'none' })
  await page.goto(app.url)
  const question = page.getByRole('heading', { name: 'Check for new versions of Foliolight?' })
  await expect(question).toBeVisible()
  await page.getByRole('button', { name: 'Settings' }).click()
  const box = page.getByRole('checkbox', { name: 'Check for new versions once a day' })
  await box.click()
  await expect(box).toBeChecked()
  await box.click()
  await expect(box).not.toBeChecked()
  await page.keyboard.press('Escape')
  await expect(page.getByRole('dialog', { name: 'Settings' })).toHaveCount(0)
  await expect(question).toHaveCount(0)
})

test('a no is remembered', async ({ app, page }) => {
  await app.call('changeSettings', { 'updates.asked': false })
  await page.goto(app.url)
  await page.getByRole('button', { name: 'Do not check' }).click()
  const question = page.getByRole('heading', { name: 'Check for new versions of Foliolight?' })
  await expect(question).toHaveCount(0)
  await page.reload()
  await expect(page.getByRole('button', { name: 'Settings' })).toBeVisible()
  await expect(question).toHaveCount(0)
  expect(await app.call('updateCheck', { now: true })).toEqual({ state: 'off', page: PAGE })
})
