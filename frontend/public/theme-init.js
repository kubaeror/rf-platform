;(function () {
  try {
    var stored = null
    try {
      stored = window.localStorage.getItem('ui-theme')
    } catch (error) {
      stored = null
    }
    var prefersDark =
      typeof window.matchMedia === 'function' &&
      window.matchMedia('(prefers-color-scheme: dark)').matches
    var theme =
      stored === 'light' || stored === 'dark'
        ? stored
        : prefersDark
          ? 'dark'
          : 'light'
    var root = document.documentElement
    root.classList.remove('light', 'dark')
    root.classList.add(theme)
    root.style.colorScheme = theme
    var meta = document.querySelector('meta[name="theme-color"]')
    if (meta) {
      meta.setAttribute(
        'content',
        theme === 'dark'
          ? 'oklch(14.5% .008 225)'
          : 'oklch(99% .003 225)',
      )
    }
  } catch (error) {
    // Keep the light no-JS fallback when theming is unavailable.
  }
})()
