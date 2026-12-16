import { beforeEach, describe, expect, it, vi } from 'vitest'

import {
  queryVisibleFeatures,
  registerMapHandle,
  subscribeViewport,
  type MapHandle,
} from './mapHandle'

beforeEach(() => {
  registerMapHandle(null)
})

describe('mapHandle viewport subscriptions', () => {
  it('uses the live registered handle, not the handle present at subscribe time', () => {
    const firstListeners = new Set<() => void>()
    const secondListeners = new Set<() => void>()
    const firstSubscribe = vi.fn((listener: () => void) => {
      firstListeners.add(listener)
      return () => firstListeners.delete(listener)
    })
    const secondSubscribe = vi.fn((listener: () => void) => {
      secondListeners.add(listener)
      return () => secondListeners.delete(listener)
    })

    registerMapHandle({ subscribeViewport: firstSubscribe })
    const listener = vi.fn()
    const unsubscribe = subscribeViewport(listener)
    expect(firstSubscribe).toHaveBeenCalledTimes(1)

    registerMapHandle({ subscribeViewport: secondSubscribe })
    expect(firstListeners.size).toBe(0)
    expect(secondListeners.size).toBe(1)
    expect(listener).toHaveBeenCalledTimes(1)

    secondListeners.forEach((notify) => notify())
    expect(listener).toHaveBeenCalledTimes(2)

    unsubscribe()
    expect(secondListeners.size).toBe(0)
  })

  it('subscribes and refreshes when a handle registers after the listener', () => {
    const listener = vi.fn()
    const unsubscribe = subscribeViewport(listener)
    const listeners = new Set<() => void>()
    const subscribe = vi.fn((next: () => void) => {
      listeners.add(next)
      return () => listeners.delete(next)
    })

    registerMapHandle({ subscribeViewport: subscribe })

    expect(subscribe).toHaveBeenCalledTimes(1)
    expect(listener).toHaveBeenCalledTimes(1)
    listeners.forEach((notify) => notify())
    expect(listener).toHaveBeenCalledTimes(2)

    unsubscribe()
    expect(listeners.size).toBe(0)
  })

  it('delegates queries to the currently registered handle', () => {
    const first = vi.fn(() => [])
    const second = vi.fn(() => [
      {
        id: 'f-1',
        layerId: 'stations-circles',
        title: 'Stacja',
        properties: {},
        lngLat: [21, 52] as [number, number],
      },
    ])

    registerMapHandle({ queryVisibleFeatures: first })
    expect(queryVisibleFeatures()).toEqual([])

    registerMapHandle({ queryVisibleFeatures: second } as Partial<MapHandle>)
    expect(queryVisibleFeatures()).toHaveLength(1)
    expect(second).toHaveBeenCalledTimes(1)
  })
})
