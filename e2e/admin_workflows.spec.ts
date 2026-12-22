import { readFile } from 'node:fs/promises'
import { expect, test } from '@playwright/test'
import {
  cleanupFixture,
  componentImageCount,
  createSession,
  installSession,
  seedOverdueLoan,
  seedKioskCatalog,
} from './support/fixtures'

test('admin writes off an overdue item, reconciles it, and exports filtered records', async ({ page }) => {
  const admin = await createSession('ADMIN')
  const fixture = await seedOverdueLoan(admin)

  try {
    await installSession(page, admin)
    await page.goto('/admin/overdue')
    await expect(page.getByRole('heading', { name: 'Overdue loans' })).toBeVisible()
    const overdueRow = page.getByRole('row').filter({ hasText: 'E2E Overdue Member' })
    await expect(overdueRow).toBeVisible()
    await overdueRow.getByLabel('Reason').fill('Confirmed missing during end-of-term count')
    await overdueRow.getByRole('button', { name: 'Write off' }).click()
    await expect(page.getByRole('status')).toContainText('Wrote off 1 pieces')
    await expect(page.getByText('No overdue loan items.')).toBeVisible()

    await page.goto(`/admin/reconciliation?componentId=${fixture.componentId}`)
    await expect(page.getByText('Consistent', { exact: true })).toBeVisible()
    await expect(page.getByText('All balance buckets and open loans reconcile.')).toBeVisible()

    await page.goto('/admin/transactions')
    await expect(page.getByRole('heading', { name: 'Transactions' })).toBeVisible()
    await expect(page.getByRole('cell', { name: 'DISPOSAL' })).toBeVisible()
    const downloadPromise = page.waitForEvent('download')
    await page.getByRole('link', { name: 'Export filtered CSV' }).click()
    const download = await downloadPromise
    expect(download.suggestedFilename()).toBe('transactions.csv')

    await page.goto(`/admin/reconciliation?componentId=${fixture.componentId}`)
    const report = await page.request.get(`/api/admin/reconciliation/${fixture.componentId}`)
    expect(report.status()).toBe(200)
    const root = page.locator('html')
    await expect(root).toHaveAttribute('data-theme', /light|dark/)
    const themeBefore = await root.getAttribute('data-theme')
    await page.getByRole('button', { name: /Toggle theme/ }).click()
    await expect(root).toHaveAttribute('data-theme', themeBefore === 'dark' ? 'light' : 'dark')
    await page.keyboard.press('Tab')
    await expect(page.locator(':focus')).toBeVisible()
  } finally {
    await cleanupFixture(fixture)
  }
})

test('admin uploads a component photo and removes it', async ({ page }) => {
  const admin = await createSession('ADMIN')
  const catalog = await seedKioskCatalog()
  try {
    await installSession(page, admin)
    await page.goto('/admin/inventory')
    const componentRow = page.getByRole('row').filter({ hasText: catalog.openComponentName })
    await expect(componentRow).toBeVisible()
    const png = await readFile(new URL('../apps/api/tests/fixtures/one-pixel.png', import.meta.url))
    await componentRow.getByLabel(`Photo for ${catalog.openComponentName}`).setInputFiles({
      name: 'one-pixel.png',
      mimeType: 'image/png',
      buffer: png,
    })
    await componentRow.getByRole('button', { name: 'Upload' }).click()
    await expect(page.getByRole('status')).toContainText(`Photo updated for ${catalog.openComponentName}`)
    await expect.poll(async () => componentImageCount(catalog.openComponentId)).toBe(1)
    await expect(componentRow.getByRole('button', { name: 'Remove photo' })).toBeVisible()
    await componentRow.getByRole('button', { name: 'Remove photo' }).click()
    await expect(page.getByRole('status')).toContainText(`Photo removed for ${catalog.openComponentName}`)
    await expect.poll(async () => componentImageCount(catalog.openComponentId)).toBe(0)
  } finally {
    await cleanupFixture({ admin, categoryId: catalog.categoryId, componentIds: [catalog.openComponentId, catalog.consumableComponentId, catalog.lockedComponentId] })
  }
})
