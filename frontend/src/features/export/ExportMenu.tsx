import { Download, Loader2 } from 'lucide-react'
import { useState } from 'react'

import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'

import {
  EXPORT_FORMATS,
  downloadExport,
  type ExportFormat,
  type ExportParams,
  type ExportResource,
} from './download'

export interface ExportMenuProps {
  resource: ExportResource
  params: ExportParams
  disabled?: boolean
}

/**
 * Download menu for station/repeater exports. There is intentionally no BTS
 * resource: file export of BTS data is blocked by the data export policy.
 */
export function ExportMenu({
  resource,
  params,
  disabled = false,
}: ExportMenuProps) {
  const [pendingFormat, setPendingFormat] = useState<ExportFormat | null>(null)
  const isLoading = pendingFormat !== null

  async function handleExport(format: ExportFormat) {
    if (isLoading || disabled) {
      return
    }

    setPendingFormat(format)
    try {
      await downloadExport({ resource, format, params })
    } finally {
      setPendingFormat(null)
    }
  }

  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={disabled || isLoading}
          aria-label="Eksportuj"
          aria-busy={isLoading || undefined}
          className="pointer-coarse:min-h-11 pointer-coarse:min-w-11"
        >
          {isLoading ? (
            <Loader2 aria-hidden="true" className="animate-spin" />
          ) : (
            <Download aria-hidden="true" />
          )}
          <span>{isLoading ? 'Pobieranie…' : 'Eksportuj'}</span>
        </Button>
      </DropdownMenuTrigger>

      <DropdownMenuContent align="end">
        {EXPORT_FORMATS.map((option) => (
          <DropdownMenuItem
            key={option.value}
            disabled={isLoading}
            onSelect={() => {
              void handleExport(option.value)
            }}
          >
            <Download aria-hidden="true" />
            {option.label}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
