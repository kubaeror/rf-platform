import { Navigate, Route, Routes } from 'react-router-dom'

function PlaceholderPage({ title }: { title: string }) {
  return (
    <section className="flex flex-1 items-center justify-center p-6 text-sm text-muted-foreground">
      {title}
    </section>
  )
}

function App() {
  return (
    <div
      data-testid="app-shell"
      data-theme="dark"
      className="flex min-h-dvh flex-col bg-background text-foreground"
    >
      <header className="flex h-14 shrink-0 items-center gap-3 border-b border-border bg-card px-4">
        <span aria-hidden="true" className="size-2.5 rounded-full bg-primary" />
        <h1 className="text-base font-semibold tracking-tight">RF Platform</h1>
        <span className="text-xs text-muted-foreground">
          Analiza widma radiowego
        </span>
      </header>

      <main className="flex min-h-0 flex-1">
        <Routes>
          <Route path="/" element={<Navigate to="/map" replace />} />
          <Route path="/map" element={<PlaceholderPage title="Mapa" />} />
          <Route
            path="*"
            element={<PlaceholderPage title="Nie znaleziono strony" />}
          />
        </Routes>
      </main>
    </div>
  )
}

export default App
