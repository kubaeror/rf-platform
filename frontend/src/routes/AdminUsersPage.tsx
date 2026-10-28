export function AdminUsersPage() {
  return (
    <section
      data-testid="admin-users-page"
      aria-labelledby="admin-users-title"
      className="flex h-full flex-col gap-2 overflow-y-auto p-6"
    >
      <h2 id="admin-users-title" className="text-lg font-semibold">
        Użytkownicy
      </h2>
      <p className="text-sm text-muted-foreground">
        Zarządzanie kontami pojawi się w kolejnym kroku.
      </p>
    </section>
  )
}
