export function AdminIngestRunsPage() {
  return (
    <section
      data-testid="admin-ingest-runs-page"
      aria-labelledby="admin-ingest-runs-title"
      className="flex h-full flex-col gap-2 overflow-y-auto p-6"
    >
      <h2 id="admin-ingest-runs-title" className="text-lg font-semibold">
        Historia importów
      </h2>
      <p className="text-sm text-muted-foreground">
        Status importów pojawi się w kolejnym kroku.
      </p>
    </section>
  )
}
