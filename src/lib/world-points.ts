// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

export interface WorldPin {
  x: number
  z: number
  y?: number
  name: string
}

export function blockAt({ lat, lng }: { lat: number; lng: number }) {
  return { x: Math.floor(lng), z: Math.floor(-lat) }
}

export function validColumn({ x, z }: { x: number; z: number }) {
  return Number.isInteger(x) && Number.isInteger(z) && Math.abs(x) < 30000000 && Math.abs(z) < 30000000
}

export function teleportCommand(x: number, y: number | undefined, z: number) {
  if (!validColumn({ x, z }) || (y !== undefined && !Number.isSafeInteger(y))) return null
  return `/tp ${x} ${y ?? '~'} ${z}`
}

export function parsePins(value: string | null): WorldPin[] {
  const pins: unknown = JSON.parse(value ?? '[]')
  if (!Array.isArray(pins) || !pins.every((p) =>
    p && validColumn(p) && (p.y === undefined || Number.isSafeInteger(p.y)) &&
    typeof p.name === 'string' && p.name.length <= 64,
  )) throw new Error('Invalid world markers')
  return pins
}
