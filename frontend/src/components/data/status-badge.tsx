import type { ComponentProps, ReactNode } from 'react'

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

export interface StatusBadgeProps
  extends Omit<ComponentProps<typeof Badge>, 'variant' | 'children'> {
  tone?: StatusTone
  children: ReactNode
}

/** Status badge wrapper mapping semantic tones to shared Badge variants. */
export function StatusBadge({
  tone = 'neutral',
  children,
  className,
  ...props
}: StatusBadgeProps) {
  return (
    <Badge
      {...props}
      variant={TONE_VARIANT[tone]}
      className={cn(className)}
    >
      {children}
    </Badge>
  )
}
