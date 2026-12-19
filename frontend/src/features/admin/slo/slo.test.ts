import { describe, expect, it } from 'vitest'

import {
  backupKindLabel,
  formatSloDuration,
  SLO_BACKUP_RPO_HOURS,
  SLO_BACKUP_STALE_AFTER_SECS,
  SLO_BACKUP_STATUS_NOTE,
  sloBackupStaleLabel,
  sloBackupStaleTone,
  sloBackupStatusLabel,
  sloBackupStatusTone,
  sloPercentLabel,
  sloPercentTone,
  sloSourceStateLabel,
  sloSourceStateTone,
  sloThresholdLabel,
  sloWorkerStateLabel,
  sloWorkerStateTone,
} from './slo'

describe('SLO percentage thresholds', () => {
  it('maps percentages to success/warning/danger just like the SLO contract', () => {
    expect(sloPercentTone(100)).toBe('success')
    expect(sloPercentTone(95)).toBe('success')
    expect(sloPercentTone(94.9)).toBe('warning')
    expect(sloPercentTone(80)).toBe('warning')
    expect(sloPercentTone(79.9)).toBe('danger')
    expect(sloPercentTone(0)).toBe('danger')
  })

  it('keeps missing or non-finite percentages neutral as Brak danych', () => {
    for (const value of [null, undefined, Number.NaN, Number.POSITIVE_INFINITY]) {
      expect(sloPercentTone(value)).toBe('neutral')
      expect(sloPercentLabel(value)).toBe('Brak danych')
      expect(sloThresholdLabel(value)).toBe('Brak danych')
    }
  })

  it('formats valid percentages with Polish decimal separators', () => {
    expect(sloPercentLabel(95)).toBe('95,0%')
    expect(sloPercentLabel(66.666)).toBe('66,7%')
    expect(sloPercentLabel(0)).toBe('0,0%')
  })

  it('labels each threshold tone in Polish', () => {
    expect(sloThresholdLabel(99)).toBe('W normie')
    expect(sloThresholdLabel(85)).toBe('Uwaga')
    expect(sloThresholdLabel(50)).toBe('Krytyczne')
  })
})

describe('SLO state helpers', () => {
  it('labels and tones source states in Polish', () => {
    expect(sloSourceStateLabel('FRESH')).toBe('Świeże')
    expect(sloSourceStateLabel('STALE')).toBe('Nieaktualne')
    expect(sloSourceStateLabel('UNTRIED')).toBe('Nietestowane')
    expect(sloSourceStateLabel('SOMETHING_ELSE')).toBe('Nieznany stan')

    expect(sloSourceStateTone('FRESH')).toBe('success')
    expect(sloSourceStateTone('STALE')).toBe('danger')
    expect(sloSourceStateTone('UNTRIED')).toBe('neutral')
    expect(sloSourceStateTone('SOMETHING_ELSE')).toBe('neutral')
  })

  it('is safe for inherited Object.prototype keys in state and backup lookups', () => {
    for (const key of [
      'constructor',
      'toString',
      '__proto__',
      'hasOwnProperty',
      'valueOf',
    ]) {
      expect(sloSourceStateLabel(key)).toBe('Nieznany stan')
      expect(sloSourceStateTone(key)).toBe('neutral')
      expect(sloWorkerStateLabel(key)).toBe('Nieznany stan')
      expect(sloWorkerStateTone(key)).toBe('neutral')
      expect(sloBackupStatusLabel(key)).toBe('Nieznany stan')
      expect(sloBackupStatusTone(key)).toBe('neutral')
      expect(backupKindLabel(key)).toBe(key)
    }
  })

  it('labels and tones worker states in Polish', () => {
    expect(sloWorkerStateLabel('HEALTHY')).toBe('Zdrowy')
    expect(sloWorkerStateLabel('UNHEALTHY')).toBe('Niesprawny')
    expect(sloWorkerStateLabel('UNKNOWN')).toBe('Nieznany')
    expect(sloWorkerStateLabel('NEVER_RUN')).toBe('Jeszcze nie uruchomiono')
    expect(sloWorkerStateLabel('SOMETHING_ELSE')).toBe('Nieznany stan')

    expect(sloWorkerStateTone('HEALTHY')).toBe('success')
    expect(sloWorkerStateTone('UNHEALTHY')).toBe('danger')
    expect(sloWorkerStateTone('UNKNOWN')).toBe('neutral')
    expect(sloWorkerStateTone('NEVER_RUN')).toBe('warning')
    expect(sloWorkerStateTone('SOMETHING_ELSE')).toBe('neutral')
  })
})

describe('formatSloDuration', () => {
  it('formats freshness thresholds and intervals in compact Polish units', () => {
    expect(formatSloDuration(45)).toBe('45 s')
    expect(formatSloDuration(60)).toBe('1 min')
    expect(formatSloDuration(900)).toBe('15 min')
    expect(formatSloDuration(3600)).toBe('1 godz.')
    expect(formatSloDuration(7200)).toBe('2 godz.')
    expect(formatSloDuration(86400)).toBe('1 dzień')
    expect(formatSloDuration(2_592_000)).toBe('30 dni')
  })

  it('returns the empty marker for missing, negative, or non-finite values', () => {
    expect(formatSloDuration(null)).toBe('—')
    expect(formatSloDuration(undefined)).toBe('—')
    expect(formatSloDuration(Number.NaN)).toBe('—')
    expect(formatSloDuration(-5)).toBe('—')
  })
})

describe('SLO backup helpers and thresholds', () => {
  it('pins the 24 h RPO and 26 h stale threshold', () => {
    expect(SLO_BACKUP_RPO_HOURS).toBe(24)
    expect(SLO_BACKUP_STALE_AFTER_SECS).toBe(93_600)
    expect(SLO_BACKUP_STALE_AFTER_SECS).toBe(
      SLO_BACKUP_RPO_HOURS * 3600 + 2 * 3600,
    )
    expect(SLO_BACKUP_STATUS_NOTE).toContain(`${SLO_BACKUP_RPO_HOURS} h`)
    expect(SLO_BACKUP_STATUS_NOTE).toContain(
      `${SLO_BACKUP_STALE_AFTER_SECS / 3600} h`,
    )
  })

  it('labels backup kinds and statuses in Polish with safe fallbacks', () => {
    expect(backupKindLabel('POSTGIS')).toBe('Backup PostGIS')
    expect(backupKindLabel('SEAWEEDFS')).toBe('Backup SeaweedFS')
    expect(backupKindLabel('OTHER')).toBe('OTHER')

    expect(sloBackupStatusLabel('SUCCESS')).toBe('Sukces')
    expect(sloBackupStatusLabel('FAILED')).toBe('Błąd')
    expect(sloBackupStatusLabel('RUNNING')).toBe('W toku')
    expect(sloBackupStatusLabel('SOMETHING_ELSE')).toBe('Nieznany stan')
    expect(sloBackupStatusTone('SUCCESS')).toBe('success')
    expect(sloBackupStatusTone('FAILED')).toBe('danger')
    expect(sloBackupStatusTone('RUNNING')).toBe('info')
    expect(sloBackupStatusTone('SOMETHING_ELSE')).toBe('neutral')

    expect(sloBackupStaleLabel(true)).toBe('Nieaktualny')
    expect(sloBackupStaleLabel(false)).toBe('Aktualny')
    expect(sloBackupStaleTone(true)).toBe('danger')
    expect(sloBackupStaleTone(false)).toBe('success')
  })
})
