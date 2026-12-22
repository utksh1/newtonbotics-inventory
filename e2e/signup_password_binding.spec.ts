import { expect, test } from '@playwright/test'
import { accountSnapshot, deleteAccountByEmail, issueBoundVerificationLink } from './support/fixtures'

const OWNER_PASSWORD = 'Owner-Password-2026!'
const ATTACKER_PASSWORD = 'Attacker-Password-2026!'

async function register(page: import('@playwright/test').Page, email: string, password: string) {
  await page.goto('/register')
  await page.getByLabel('Email address').fill(email)
  await page.getByLabel('Password').fill(password)
  await page.getByRole('button', { name: /Create account/ }).click()
  await expect(page.getByRole('status')).toContainText('Check your inbox for a verification link')
}

test('a pending sign-up keeps its own password even if someone re-registers the address', async ({ page }) => {
  const email = `e2e-bound-${crypto.randomUUID()}@nst.rishihood.edu.in`
  try {
    await register(page, email, OWNER_PASSWORD)
    const before = await accountSnapshot(email)
    expect(before).toMatchObject({ account_status: 'UNVERIFIED', email_verified: false, has_password: false })
    const ownerLink = await issueBoundVerificationLink(email)

    // A third party registers the same unverified address with a different password.
    await register(page, email, ATTACKER_PASSWORD)

    await page.goto(`/verify-email?token=${ownerLink.token}`)
    await expect(page.getByText('Enter the password you chose when registering')).toBeVisible()

    await page.getByLabel('Password').fill(ATTACKER_PASSWORD)
    await page.getByRole('button', { name: 'Verify and sign in' }).click()
    await expect(page.getByRole('alert')).toContainText('Email or password is incorrect')
    expect(await accountSnapshot(email)).toMatchObject({ email_verified: false })

    await page.getByLabel('Password').fill(OWNER_PASSWORD)
    await page.getByRole('button', { name: 'Verify and sign in' }).click()
    await expect(page).toHaveURL(/\/onboarding$/)
    expect(await accountSnapshot(email)).toMatchObject({ email_verified: true, has_password: true })

    // Only the owner's password signs in; the re-registration changed nothing.
    await page.context().clearCookies()
    for (const [password, ok] of [[ATTACKER_PASSWORD, false], [OWNER_PASSWORD, true]] as const) {
      await page.goto('/login')
      await page.getByLabel('Email address').fill(email)
      await page.getByLabel('Password').fill(password)
      await page.getByRole('button', { name: /^Sign in$/ }).click()
      if (ok) await expect(page).toHaveURL(/\/onboarding$/)
      else await expect(page.getByRole('alert')).toContainText('Email or password is incorrect')
    }
  } finally {
    await deleteAccountByEmail(email)
  }
})
