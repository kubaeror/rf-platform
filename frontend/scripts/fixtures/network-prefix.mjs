/**
 * IPv4/IPv6 CIDR canonicalizers shared by the fixture server and its tests.
 *
 * Mirrors the API `parse_prefix` parser: host bits are masked, IPv6 is
 * lowercased/RFC5952-compressed, IPv4-mapped addresses use Rust-style
 * `::ffff:a.b.c.d` notation, and prefix lengths accept leading zeros (e.g.
 * `/0024` -> `/24`) as long as their numeric value is in range.
 */

export function parseFixtureIpv4Octets(address) {
  const parts = address.split('.')
  if (parts.length !== 4) {
    return null
  }
  const octets = []
  for (const part of parts) {
    if (!/^\d{1,3}$/.test(part)) {
      return null
    }
    if (part.length > 1 && part.startsWith('0')) {
      return null
    }
    const value = Number(part)
    if (!Number.isInteger(value) || value < 0 || value > 255) {
      return null
    }
    octets.push(value)
  }
  return octets
}

export function parseFixtureIpv6Groups(address) {
  let normalized = address
  if (normalized.includes('.')) {
    const lastColon = normalized.lastIndexOf(':')
    if (lastColon < 0) {
      return null
    }
    const ipv4 = parseFixtureIpv4Octets(normalized.slice(lastColon + 1))
    if (!ipv4) {
      return null
    }
    const high = ((ipv4[0] << 8) | ipv4[1]).toString(16)
    const low = ((ipv4[2] << 8) | ipv4[3]).toString(16)
    normalized = `${normalized.slice(0, lastColon + 1)}${high}:${low}`
  }
  if (!/^[0-9a-fA-F:]+$/.test(normalized)) {
    return null
  }
  const doubleColonParts = normalized.split('::')
  if (doubleColonParts.length > 2) {
    return null
  }
  const parseGroups = (part) => {
    if (part === '') {
      return []
    }
    const groups = []
    for (const raw of part.split(':')) {
      if (!/^[0-9a-fA-F]{1,4}$/.test(raw)) {
        return null
      }
      groups.push(Number.parseInt(raw, 16))
    }
    return groups
  }
  if (doubleColonParts.length === 1) {
    const groups = parseGroups(normalized)
    return groups && groups.length === 8 ? groups : null
  }
  const head = parseGroups(doubleColonParts[0])
  const tail = parseGroups(doubleColonParts[1])
  if (!head || !tail) {
    return null
  }
  const missing = 8 - head.length - tail.length
  if (missing < 1) {
    return null
  }
  return [...head, ...Array(missing).fill(0), ...tail]
}

export function formatFixtureIpv6(groups) {
  if (
    groups.length === 8 &&
    groups.slice(0, 5).every((group) => group === 0) &&
    groups[5] === 0xffff
  ) {
    const high = groups[6] ?? 0
    const low = groups[7] ?? 0
    return `::ffff:${high >> 8}.${high & 0xff}.${low >> 8}.${low & 0xff}`
  }
  let bestStart = -1
  let bestLength = 0
  let runStart = -1
  for (let index = 0; index < groups.length; index += 1) {
    if (groups[index] === 0) {
      if (runStart < 0) {
        runStart = index
      }
      const runLength = index - runStart + 1
      if (runLength > bestLength) {
        bestStart = runStart
        bestLength = runLength
      }
    } else {
      runStart = -1
    }
  }
  const hex = groups.map((group) => group.toString(16))
  if (bestStart < 0 || bestLength < 2) {
    return hex.join(':')
  }
  const left = hex.slice(0, bestStart).join(':')
  const right = hex.slice(bestStart + bestLength).join(':')
  return `${left}::${right}`
}

function maskFixtureBytes(bytes, prefixLength) {
  return bytes.map((byte, index) => {
    const startBit = index * 8
    if (prefixLength >= startBit + 8) {
      return byte
    }
    if (prefixLength <= startBit) {
      return 0
    }
    const keep = prefixLength - startBit
    return byte & ((0xff << (8 - keep)) & 0xff)
  })
}

function parseFixturePrefixLength(lengthPart, maxLength) {
  if (lengthPart === null) {
    return maxLength
  }
  if (!/^\d+$/.test(lengthPart)) {
    return null
  }
  const parsed = Number(lengthPart)
  if (!Number.isSafeInteger(parsed) || parsed < 0 || parsed > maxLength) {
    return null
  }
  return parsed
}

/**
 * Validate and canonicalize an IPv4/IPv6 CIDR prefix (or bare address as
 * `/32` or `/128`) to match the API `parse_prefix` parser. Unsafe input is
 * rejected.
 */
export function canonicalizeFixturePrefix(raw) {
  if (typeof raw !== 'string') {
    return null
  }
  const trimmed = raw.trim()
  if (!trimmed || trimmed.length > 120) {
    return null
  }
  const parts = trimmed.split('/')
  if (parts.length > 2) {
    return null
  }
  const address = parts[0]
  if (!address || address.trim() !== address) {
    return null
  }
  const lengthPart = parts.length === 2 ? parts[1] : null
  if (!address.includes(':')) {
    const octets = parseFixtureIpv4Octets(address)
    if (!octets) {
      return null
    }
    const prefixLength = parseFixturePrefixLength(lengthPart, 32)
    if (prefixLength === null) {
      return null
    }
    const masked = maskFixtureBytes(octets, prefixLength)
    return `${masked.join('.')}/${prefixLength}`
  }
  const groups = parseFixtureIpv6Groups(address)
  if (!groups) {
    return null
  }
  const prefixLength = parseFixturePrefixLength(lengthPart, 128)
  if (prefixLength === null) {
    return null
  }
  const bytes = []
  for (const group of groups) {
    bytes.push((group >> 8) & 0xff, group & 0xff)
  }
  const masked = maskFixtureBytes(bytes, prefixLength)
  const maskedGroups = []
  for (let index = 0; index < masked.length; index += 2) {
    maskedGroups.push(((masked[index] ?? 0) << 8) | (masked[index + 1] ?? 0))
  }
  return `${formatFixtureIpv6(maskedGroups)}/${prefixLength}`
}
