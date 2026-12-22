import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'
import VerifyEmail from '../src/pages/auth/VerifyEmail'

function jsonResponse(status: number, body: unknown) {
  return Promise.resolve(new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } }))
}

function renderPage() {
  return render(
    <MemoryRouter initialEntries={['/verify-email?token=abc']}>
      <Routes>
        <Route path="/verify-email" element={<VerifyEmail />} />
        <Route path="/profile" element={<div>profile page</div>} />
        <Route path="/onboarding" element={<div>onboarding page</div>} />
      </Routes>
    </MemoryRouter>,
  )
}

afterEach(() => vi.unstubAllGlobals())

describe('email verification', () => {
  it('asks for the registration password when the link is bound to one, then finishes verifying', async () => {
    const bodies: unknown[] = []
    vi.stubGlobal('fetch', vi.fn((_url: string, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as { password?: string }
      bodies.push(body)
      if (body.password === undefined) {
        return jsonResponse(400, { error: { code: 'PASSWORD_REQUIRED', message: 'Enter the password you chose when registering' } })
      }
      return jsonResponse(200, { user: { accountStatus: 'ONBOARDING', role: 'USER', memberId: null } })
    }))

    renderPage()
    const field = await screen.findByLabelText('Password')
    await userEvent.type(field, 'correct horse battery staple')
    await userEvent.click(screen.getByRole('button', { name: 'Verify and sign in' }))

    expect(await screen.findByText('onboarding page')).toBeInTheDocument()
    expect(bodies).toEqual([
      { token: 'abc' },
      { token: 'abc', password: 'correct horse battery staple' },
    ])
  })

  it('shows the server message and keeps the password form when the password is wrong', async () => {
    vi.stubGlobal('fetch', vi.fn((_url: string, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as { password?: string }
      return body.password === undefined
        ? jsonResponse(400, { error: { code: 'PASSWORD_REQUIRED', message: 'needed' } })
        : jsonResponse(401, { error: { code: 'INVALID_CREDENTIALS', message: 'Email or password is incorrect' } })
    }))

    renderPage()
    await userEvent.type(await screen.findByLabelText('Password'), 'wrong password')
    await userEvent.click(screen.getByRole('button', { name: 'Verify and sign in' }))

    expect(await screen.findByRole('alert')).toHaveTextContent('Email or password is incorrect')
    await waitFor(() => expect(screen.getByLabelText('Password')).toBeInTheDocument())
  })
})
