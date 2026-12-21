import { useEffect, useState } from 'react'

type Theme = 'light' | 'dark'

function savedTheme(): Theme {
  return localStorage.getItem('nb-theme') === 'dark' ? 'dark' : 'light'
}

export function ThemeToggle() {
  const [theme, setTheme] = useState<Theme>(savedTheme)

  useEffect(() => {
    document.documentElement.dataset.theme = theme
    localStorage.setItem('nb-theme', theme)
  }, [theme])

  return (
    <button
      className="theme-toggle"
      type="button"
      aria-label={`Toggle theme, currently ${theme}`}
      onClick={() => setTheme((value) => value === 'light' ? 'dark' : 'light')}
    >
      <span aria-hidden="true">{theme === 'light' ? '☾' : '☀'}</span>
      <span>{theme === 'light' ? 'Dark mode' : 'Light mode'}</span>
    </button>
  )
}
