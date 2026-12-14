import type { AriaRole, ReactNode } from 'react'

import { Badge } from '@/components/ui/badge'
import { cn } from '@/lib/utils'

export type StatusTone = 'neutral' | 'success' | 'warning' | 'danger' | 'info'

const TONE_VARIANT: Record<
  StatusTone,
  'secondary' | 'success' | 'warning' | 'destructive' | 'info'
> = {
  neutral: 'secondary',
  success: 'success',
  warning: 'warning',
  danger: 'destructive',
  info: 'info',
}

export interface StatusBadgeProps {
  tone?: StatusTone
  children: ReactNode
  role?: AriaRole
  className?: string
}

/** Status badge wrapper mapping semantic tones to shared Badge variants. */
export function StatusBadge({
  tone = 'neutral',
  children,
  role,
  className,
}: StatusBadgeProps) {
  return (
    <Badge
      variant={TONE_VARIANT[tone]}
      role={role}
      className={cn(className)}
    >
      {children}
    </Badge>
  )
}
