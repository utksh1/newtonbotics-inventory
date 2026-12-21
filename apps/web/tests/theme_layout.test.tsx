import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it } from 'vitest'
import { AdminLayout } from '../src/layouts/AdminLayout'

describe('admin theme and navigation', () => {
  it('persists the theme toggle and renders keyboard-accessible sidebar links', async () => {
    localStorage.clear()
    render(
      <MemoryRouter>
        <AdminLayout><div>content</div></AdminLayout>
      </MemoryRouter>,
    )

    await userEvent.click(screen.getByRole('button', { name: /theme/i }))
    expect(document.documentElement.dataset.theme).toBe('dark')
    expect(localStorage.getItem('nb-theme')).toBe('dark')
    const links = screen.getAllByRole('link')
    expect(links.length).toBeGreaterThanOrEqual(8)
    links.forEach((link) => expect(link).toHaveAccessibleName())
  })
})
