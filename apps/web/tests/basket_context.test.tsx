import { fireEvent, render, screen } from '@testing-library/react'
import { useState } from 'react'
import { expect, it } from 'vitest'
import { BasketProvider, useBasket, type BasketComponent } from '../src/context/BasketContext'

const component: BasketComponent = {
  id: 'item-1',
  name: 'Servo',
  categoryName: 'Motors',
  unit: 'pieces',
  trackingMode: 'RETURNABLE',
  storageType: 'OPEN',
  consumptionThreshold: null,
  available: 5,
}

function BasketHarness() {
  const basket = useBasket()
  const [key, setKey] = useState('')
  return <>
    <button onClick={() => basket.add(component, 1)}>Add to basket</button>
    <button onClick={() => basket.setQuantity(component.id, 2)}>Change quantity</button>
    <button onClick={() => setKey(basket.idempotencyKey('open'))}>Get key</button>
    <button onClick={basket.clear}>Clear basket</button>
    <output>{key}</output>
    <output aria-label="Line count">{basket.lines.length} lines</output>
  </>
}

it('keeps an opaque retry key until the group payload changes', () => {
  sessionStorage.clear()
  render(<BasketProvider><BasketHarness /></BasketProvider>)
  fireEvent.click(screen.getByRole('button', { name: 'Add to basket' }))
  fireEvent.click(screen.getByRole('button', { name: 'Get key' }))
  const firstKey = screen.getByText(/^[\da-f-]{36}$/).textContent
  expect(firstKey).toMatch(/^[\da-f-]{36}$/)
  expect(sessionStorage.length).toBe(1)
  expect(sessionStorage.getItem('nb-inflight-open')).toBe(firstKey)

  fireEvent.click(screen.getByRole('button', { name: 'Get key' }))
  expect(screen.getByText(/^[\da-f-]{36}$/).textContent).toBe(firstKey)

  fireEvent.click(screen.getByRole('button', { name: 'Change quantity' }))
  expect(sessionStorage.getItem('nb-inflight-open')).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: 'Get key' }))
  const nextKey = screen.getByText(/^[\da-f-]{36}$/).textContent
  expect(nextKey).not.toBe(firstKey)
  expect(sessionStorage.length).toBe(1)

  fireEvent.click(screen.getByRole('button', { name: 'Clear basket' }))
  expect(screen.getByLabelText('Line count')).toHaveTextContent('0 lines')
  expect(sessionStorage.length).toBe(0)
})
