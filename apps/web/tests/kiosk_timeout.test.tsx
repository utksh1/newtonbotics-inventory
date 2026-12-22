import { act, render, screen } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { expect, it, vi } from 'vitest'
import { BasketProvider } from '../src/context/BasketContext'
import { KioskPrivacyBoundary } from '../src/pages/kiosk/KioskPrivacyBoundary'
import { getKioskMember, setKioskMember } from '../src/pages/kiosk/session'

it('ends a kiosk session after inactivity while browsing', async () => {
  vi.useFakeTimers()
  setKioskMember({ id: 'member-1', name: 'Sam', studentId: 'NB-40' }, 120)
  const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
    new Response(JSON.stringify({ ok: true }), { status: 200, headers: { 'content-type': 'application/json' } }),
  )
  render(<BasketProvider><MemoryRouter initialEntries={['/browse']}><KioskPrivacyBoundary /><Routes><Route path="/browse" element={<p>Browse inventory</p>} /><Route path="/kiosk" element={<p>Kiosk welcome</p>} /></Routes></MemoryRouter></BasketProvider>)
  expect(screen.getByText('Browse inventory')).toBeInTheDocument()
  await act(async () => { vi.advanceTimersByTime(121_000) })
  expect(fetchSpy).toHaveBeenCalledWith('/api/kiosk/session/end', expect.any(Object))
  expect(getKioskMember()).toBeNull()
  expect(screen.getByText('Kiosk welcome')).toBeInTheDocument()
  fetchSpy.mockRestore()
  vi.useRealTimers()
})
