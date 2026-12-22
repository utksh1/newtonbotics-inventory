import { act, render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { expect, it, vi } from 'vitest'
import { KioskHome } from '../src/pages/kiosk/KioskHome'

it('clears member details and ends the kiosk session after inactivity', async () => {
  vi.useFakeTimers()
  const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
    new Response(JSON.stringify({ ok: true }), { status: 200, headers: { 'content-type': 'application/json' } }),
  )
  render(<MemoryRouter><KioskHome initialMember={{ name: 'Sam', studentId: 'NB-40' }} timeoutSeconds={120} /></MemoryRouter>)
  expect(screen.getByRole('heading', { name: 'Hello, Sam.' })).toBeInTheDocument()
  await act(async () => { vi.advanceTimersByTime(121_000) })
  expect(fetchSpy).toHaveBeenCalledWith('/api/kiosk/session/end', expect.any(Object))
  expect(screen.queryByRole('heading', { name: 'Hello, Sam.' })).not.toBeInTheDocument()
  expect(screen.queryByText('NB-40')).not.toBeInTheDocument()
  fetchSpy.mockRestore()
  vi.useRealTimers()
})
