export function MapPage() {
  return (
    <section
      data-testid="map-page"
      aria-label="Mapa"
      className="flex h-full w-full items-center justify-center bg-background p-6"
    >
      <div className="max-w-md rounded-xl border border-dashed border-border bg-card/60 px-6 py-5 text-center">
        <h2 className="text-sm font-semibold">Mapa</h2>
        <p className="mt-1 text-sm text-muted-foreground">
          Warstwy mapy, wyszukiwanie i filtry pojawią się w kolejnym kroku.
        </p>
      </div>
    </section>
  )
}
