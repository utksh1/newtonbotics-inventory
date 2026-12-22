export function normalizeIdentifier(raw: string): string {
  const identifier = [...raw]
    .filter((character) => character !== ':' && !/\s/u.test(character) && !/\p{Cc}/u.test(character))
    .map((character) => {
      const code = character.charCodeAt(0)
      return code >= 0x61 && code <= 0x7a ? String.fromCharCode(code - 0x20) : character
    })
    .join('')

  if (!identifier || [...identifier].length > 128) {
    throw new Error('Card identifier must contain 1 to 128 usable characters')
  }

  return identifier
}
