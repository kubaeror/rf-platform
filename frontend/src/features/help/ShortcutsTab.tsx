import {
  SHORTCUT_SCOPE_LABELS,
  SHORTCUTS,
} from './shortcuts'

/** Accessible table of the keyboard shortcuts implemented by the app. */
export function ShortcutsTab() {
  return (
    <div className="flex min-w-0 flex-col gap-3">
      <p className="text-xs break-words text-muted-foreground">
        Skróty globalne działają w całej aplikacji poza polami formularzy.
        Skróty mapy działają, gdy fokus jest na obszarze mapy, a Esc zamyka
        okna dialogowe i menu.
      </p>

      <div className="min-w-0 overflow-hidden rounded-lg border border-border">
        <table className="w-full table-fixed border-collapse text-left text-sm">
          <caption className="sr-only">
            Skróty klawiszowe w RF Platform
          </caption>
          <colgroup>
            <col className="w-[36%]" />
            <col className="w-[42%]" />
            <col className="w-[22%]" />
          </colgroup>
          <thead className="bg-muted/50 text-xs text-muted-foreground">
            <tr>
              <th scope="col" className="p-2 font-medium">
                Klawisze
              </th>
              <th scope="col" className="p-2 font-medium">
                Akcja
              </th>
              <th scope="col" className="p-2 font-medium">
                Zakres
              </th>
            </tr>
          </thead>
          <tbody>
            {SHORTCUTS.map((shortcut) => (
              <tr
                key={`${shortcut.scope}-${shortcut.label}`}
                className="border-t border-border align-top"
              >
                <td className="p-2">
                  <span className="flex min-w-0 flex-wrap gap-1">
                    {shortcut.keys.map((key) => (
                      <kbd
                        key={key}
                        className="inline-flex min-h-5 items-center rounded border border-border bg-muted px-1.5 py-0.5 font-mono text-[0.7rem] leading-none text-foreground"
                      >
                        {key}
                      </kbd>
                    ))}
                  </span>
                </td>
                <td className="p-2 break-words">{shortcut.label}</td>
                <td className="p-2 text-xs break-words text-muted-foreground">
                  {SHORTCUT_SCOPE_LABELS[shortcut.scope]}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  )
}
