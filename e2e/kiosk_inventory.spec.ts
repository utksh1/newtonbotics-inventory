import { expect, test } from '@playwright/test'
import AxeBuilder from '@axe-core/playwright'
import {
  authorizeKiosk,
  cleanupFixture,
  createSession,
  componentBalance,
  installSession,
  seedKioskCatalog,
  seedMember,
  seedOverdueCheckout,
} from './support/fixtures'

test('authorized kiosk identifies by student ID, revokes the admin session, and clears member details', async ({ page }) => {
  const admin = await createSession('ADMIN')
  const member = await seedMember('E2E Kiosk Member')
  const catalog = await seedKioskCatalog()
  let device: Awaited<ReturnType<typeof authorizeKiosk>> | undefined

  try {
    const kioskDevice = await authorizeKiosk(admin)
    device = kioskDevice
    await installSession(page, admin)
    await page.context().addCookies([{ name: 'nb_kiosk_device', value: kioskDevice.token, url: process.env.E2E_BASE_URL ?? 'http://localhost:3110', httpOnly: true, sameSite: 'Strict' }])
    await page.goto('/kiosk')
    await expect(page.getByText(`Ready · ${kioskDevice.label}`)).toBeVisible()
    await page.getByLabel('Or enter your student ID').fill(member.studentId)
    await page.getByRole('button', { name: 'Continue' }).click()
    await expect(page.getByRole('heading', { name: 'Hello, E2E Kiosk Member.' })).toBeVisible()
    await expect(page.getByText('This screen clears after 120 seconds without activity.')).toBeVisible()
    const personalSession = await page.request.get('/api/admin/overview')
    expect(personalSession.status()).toBe(401)
    const kioskResponse = await page.request.get('/api/kiosk/status')
    expect(kioskResponse.headers()['cache-control']).toBe('no-store')

    const initialCatalogLoaded = page.waitForResponse((response) => new URL(response.url()).pathname === '/api/components' && response.status() === 200)
    await page.getByRole('button', { name: 'Take items' }).click()
    await initialCatalogLoaded
    await expect(page.locator('.component-card').filter({ hasText: catalog.openComponentName })).toBeVisible()
    const openCard = page.locator('.component-card').filter({ hasText: catalog.openComponentName })
    await openCard.getByLabel(`Quantity for ${catalog.openComponentName}`).fill('2')
    await openCard.getByRole('button', { name: 'Add' }).click()
    const consumableCard = page.locator('.component-card').filter({ hasText: catalog.consumableComponentName })
    await consumableCard.getByRole('button', { name: 'Add' }).click()
    await page.getByRole('link', { name: /Review basket/ }).click()
    await page.getByRole('button', { name: 'Submit available groups' }).click()
    await expect(page.getByRole('heading', { name: 'Your items are submitted' })).toBeVisible()
    await expect.poll(async () => (await componentBalance(catalog.openComponentId))?.borrowed).toBe(2)
    await expect.poll(async () => (await componentBalance(catalog.consumableComponentId))?.available).toBe(4)

    await page.goto('/kiosk')
    await page.getByLabel('Or enter your student ID').fill(member.studentId)
    await page.getByRole('button', { name: 'Continue' }).click()
    await expect(page.getByRole('heading', { name: 'Hello, E2E Kiosk Member.' })).toBeVisible()
    await page.getByRole('button', { name: 'Return items' }).click()
    await page.getByLabel(`Working quantity for ${catalog.openComponentName}`).fill('1')
    await page.getByLabel(`Damaged quantity for ${catalog.openComponentName}`).fill('1')
    await page.getByRole('button', { name: 'Record return' }).click()
    await expect(page.getByRole('heading', { name: 'Return submitted' })).toBeVisible()
    await expect.poll(async () => (await componentBalance(catalog.openComponentId))?.damaged).toBe(1)
    await expect.poll(async () => (await componentBalance(catalog.openComponentId))?.borrowed).toBe(0)

    await page.goto('/kiosk')
    await page.getByLabel('Or enter your student ID').fill(member.studentId)
    await page.getByRole('button', { name: 'Continue' }).click()
    const nextCatalogLoaded = page.waitForResponse((response) => new URL(response.url()).pathname === '/api/components' && response.status() === 200)
    await page.getByRole('button', { name: 'Take items' }).click()
    await nextCatalogLoaded
    await expect(page.locator('.component-card').filter({ hasText: catalog.consumableComponentName })).toBeVisible()
    const nextConsumableCard = page.locator('.component-card').filter({ hasText: catalog.consumableComponentName })
    await nextConsumableCard.getByRole('button', { name: 'Add' }).click()
    await page.getByRole('link', { name: /Review basket/ }).click()
    await page.getByRole('button', { name: 'Submit available groups' }).click()
    await expect(page.getByRole('heading', { name: 'Your items are submitted' })).toBeVisible()
    await expect.poll(async () => (await componentBalance(catalog.consumableComponentId))?.available).toBe(3)
    await page.goBack()
    await expect(page.getByText('E2E Kiosk Member')).toHaveCount(0)
  } finally {
    await cleanupFixture({ admin, memberId: member.memberId, categoryId: catalog.categoryId, componentIds: [catalog.openComponentId, catalog.consumableComponentId, catalog.lockedComponentId], kioskDeviceId: device?.id })
  }
})

test('kiosk home lists outstanding rentals and flags overdue items', async ({ page }) => {
  const admin = await createSession('ADMIN')
  const member = await seedMember('E2E Kiosk Overdue Member')
  const catalog = await seedKioskCatalog()
  let device: Awaited<ReturnType<typeof authorizeKiosk>> | undefined

  try {
    await seedOverdueCheckout(member.memberId, catalog.openComponentId)
    device = await authorizeKiosk(admin)
    await installSession(page, admin)
    await page.context().addCookies([{ name: 'nb_kiosk_device', value: device.token, url: process.env.E2E_BASE_URL ?? 'http://localhost:3110', httpOnly: true, sameSite: 'Strict' }])
    await page.goto('/kiosk')
    await page.getByLabel('Or enter your student ID').fill(member.studentId)
    await page.getByRole('button', { name: 'Continue' }).click()

    await expect(page.getByRole('heading', { name: 'Current rentals' })).toBeVisible()
    await expect(page.getByRole('status')).toContainText('Overdue items need attention')
    const loan = page.locator('.kiosk-loan-list li').filter({ hasText: catalog.openComponentName })
    await expect(loan).toContainText('OVERDUE')
    await expect(loan).toContainText('1 pieces')
    const accessibility = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa']).analyze()
    expect(accessibility.violations).toEqual([])
  } finally {
    await cleanupFixture({ admin, memberId: member.memberId, categoryId: catalog.categoryId, componentIds: [catalog.openComponentId, catalog.consumableComponentId, catalog.lockedComponentId], kioskDeviceId: device?.id })
  }
})
