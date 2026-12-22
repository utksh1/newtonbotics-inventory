import { describe, expect, it, vi } from 'vitest'
import { normalizeIdentifier } from '../src/reader/normalize'
import { createKeyboardReader } from '../src/reader/keyboardReader'

describe('card reader adapter', () => {
  it('normalizes colons, control characters, whitespace, and case', () => {
    expect(normalizeIdentifier('\u0002 04:a2:1b:f9 \u0003')).toBe('04A21BF9')
    expect(() => normalizeIdentifier('')).toThrow()
    expect(() => normalizeIdentifier('x'.repeat(129))).toThrow()
  })

  it('emits one read per suffix and debounces duplicate identifiers', () => {
    vi.useFakeTimers()
    const reader = createKeyboardReader({ suffix: 'Enter', debounceMs: 1500 })
    const reads: string[] = []
    reader.onRead((identifier) => reads.push(identifier))
    reader.start()
    for (const key of '04A21BF9') window.dispatchEvent(new KeyboardEvent('keydown', { key }))
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter' }))
    for (const key of '04A21BF9') window.dispatchEvent(new KeyboardEvent('keydown', { key }))
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter' }))
    expect(reads).toEqual(['04A21BF9'])
    vi.advanceTimersByTime(1600)
    for (const key of '04A21BF9') window.dispatchEvent(new KeyboardEvent('keydown', { key }))
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter' }))
    expect(reads).toEqual(['04A21BF9', '04A21BF9'])
    reader.stop()
    vi.useRealTimers()
  })

  it('clears incomplete scans after a stall and ignores input fields', () => {
    vi.useFakeTimers()
    const reader = createKeyboardReader({ suffix: 'Enter', stallTimeoutMs: 100 })
    const reads: string[] = []
    reader.onRead((identifier) => reads.push(identifier))
    reader.start()
    window.dispatchEvent(new KeyboardEvent('keydown', { key: '0' }))
    vi.advanceTimersByTime(101)
    for (const key of '04A21BF9') window.dispatchEvent(new KeyboardEvent('keydown', { key }))
    const input = document.createElement('input')
    document.body.append(input)
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
    expect(reads).toEqual([])
    reader.stop()
    input.remove()
    vi.useRealTimers()
  })
})
