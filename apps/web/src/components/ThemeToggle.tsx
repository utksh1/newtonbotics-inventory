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

  function toggleTheme() {
    const root = document.documentElement
    root.dataset.themeSwitching = 'true'
    setTheme((value) => value === 'light' ? 'dark' : 'light')
    window.setTimeout(() => { delete root.dataset.themeSwitching }, 200)
  }

  return (
    <button
      className="theme-toggle"
      type="button"
      onClick={toggleTheme}
    >
      <span aria-hidden="true">{theme === 'light' ? '☾' : '☀'}</span>
      <span>{theme === 'light' ? 'Dark mode' : 'Light mode'}</span>
    </button>
  )
}
