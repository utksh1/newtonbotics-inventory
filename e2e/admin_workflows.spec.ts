import { readFile } from 'node:fs/promises'
import AxeBuilder from '@axe-core/playwright'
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
    const themeButton = page.getByRole('button', { name: themeBefore === 'dark' ? 'Light mode' : 'Dark mode' })
    await themeButton.click()
    await expect(root).toHaveAttribute('data-theme', themeBefore === 'dark' ? 'light' : 'dark')
    await expect(page.getByRole('button', { name: themeBefore === 'dark' ? 'Dark mode' : 'Light mode' })).toBeVisible()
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

    const stockAdjustment = componentRow.locator('.stock-adjust-details form')
    await componentRow.getByText('Reclassify or correct count').click()
    await stockAdjustment.getByLabel('Move from').selectOption('available')
    await stockAdjustment.getByLabel('Move to').selectOption('damaged')
    await stockAdjustment.getByLabel('Quantity').fill('1')
    await stockAdjustment.getByLabel('Reason').fill('Move one damaged servo into the damaged bucket')
    await stockAdjustment.getByRole('button', { name: 'Reclassify stock' }).click()
    await expect(page.getByRole('status')).toContainText(`Stock reclassified for ${catalog.openComponentName}`)
    await expect(componentRow.getByRole('cell').nth(2)).toContainText('4 pieces')
    await expect(componentRow.getByRole('cell').nth(4)).toHaveText('1')

    await stockAdjustment.getByLabel('Adjustment type').selectOption('COUNT_CORRECTION')
    await stockAdjustment.getByRole('combobox').nth(1).selectOption('damaged')
    await stockAdjustment.getByLabel('Signed change').fill('1')
    await stockAdjustment.getByLabel('Reason').fill('Physical count found one more damaged servo')
    const accessibility = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa']).analyze()
    expect(accessibility.violations).toEqual([])
    await stockAdjustment.getByRole('button', { name: 'Save count correction' }).click()
    await expect(page.getByRole('status')).toContainText(`Stock count corrected for ${catalog.openComponentName}`)
    await expect(componentRow.getByRole('cell').nth(4)).toHaveText('2')
    await expect(componentRow.getByRole('cell').nth(5)).toHaveText('6')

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
