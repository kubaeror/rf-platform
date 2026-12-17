import { describe, expect, it } from 'vitest'

import {
  classifyAudibility,
  erpDbwToEirpDbm,
  fsplDb,
  receivedPowerDbm,
} from './linkBudget'

describe('linkBudget', () => {
  it('matches the backend free-space path loss example', () => {
    const fspl = fsplDb(10, 100_000_000)
    expect(Math.abs(fspl - 92.44)).toBeLessThan(0.01)
  })

  it('converts ERP dBW to EIRP dBm with the half-wave dipole offset', () => {
    expect(Math.abs(erpDbwToEirpDbm(20) - 52.15)).toBeLessThan(0.01)
    expect(Math.abs(erpDbwToEirpDbm(0) - 32.15)).toBeLessThan(0.01)
  })

  it('computes received power with gain and feedline loss', () => {
    const power = receivedPowerDbm({
      eirpDbm: 30,
      distanceKm: 10,
      freqHz: 100_000_000,
      gainDbi: 0,
      lossDb: 0,
    })
    expect(Math.abs(power - -62.44)).toBeLessThan(0.01)

    const withReceiver = receivedPowerDbm({
      eirpDbm: 52.15,
      distanceKm: 10,
      freqHz: 100_000_000,
      gainDbi: 2.5,
      lossDb: 1.5,
    })
    expect(Math.abs(withReceiver - -39.29)).toBeLessThan(0.01)
  })

  it('classifies audibility with inclusive thresholds and a 6 dB marginal margin', () => {
    expect(classifyAudibility(-100, -100)).toBe('AUDIBLE')
    expect(classifyAudibility(-90, -100)).toBe('AUDIBLE')
    expect(classifyAudibility(-105.9, -100)).toBe('MARGINAL')
    expect(classifyAudibility(-106, -100)).toBe('MARGINAL')
    expect(classifyAudibility(-106.1, -100)).toBe('OUT_OF_RANGE')
  })
})
