// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useState } from 'react'
import L from 'leaflet'
import { Compass, Grid2X2, Navigation, Trees } from 'lucide-react'
import { useAnimatedList } from '../hooks/useGsapAnimations.ts'
import { useI18n } from '../i18n/index.tsx'
import { parseCoordinates, slimeChunk, type BiomeArea } from '../lib/world-seed.ts'
import { validColumn } from '../lib/world-points.ts'
import type { CachedTileLayer } from '../lib/world-tile-layer.ts'
import type { BiomePalette } from '../types/index.ts'
import { Button, Input, Switch, Tooltip } from './ui/index.ts'

const prefix = 'instanceDetail.worldPreview'
type Navigation = {
  map: L.Map
  navigate: (point: { x: number; z: number }) => void
}

class ChunkLayer extends L.GridLayer {
  constructor(
    private grid: boolean,
    private seed: bigint | null,
    private theme: CSSStyleDeclaration,
  ) {
    super({ minZoom: 0, maxZoom: 4, className: 'world-chunks', zIndex: 2, keepBuffer: 1 })
  }

  createTile(coords: L.Coords) {
    const canvas = document.createElement('canvas')
    canvas.width = canvas.height = 256
    const ctx = canvas.getContext('2d')!
    const size = 16 * 2 ** coords.z
    const count = 256 / size
    const primary = this.theme.getPropertyValue('--primary')
    const foreground = this.theme.getPropertyValue('--foreground')
    const background = this.theme.getPropertyValue('--background')
    if (this.seed !== null) {
      ctx.fillStyle = `hsl(${primary} / 0.45)`
      ctx.strokeStyle = `hsl(${primary})`
      ctx.lineWidth = 2
      for (let j = 0; j < count; j++) {
        for (let i = 0; i < count; i++) {
          if (!slimeChunk(this.seed, coords.x * count + i, coords.y * count + j)) continue
          ctx.fillRect(i * size, j * size, size, size)
          ctx.strokeRect(i * size + 2, j * size + 2, size - 4, size - 4)
        }
      }
    }
    if (this.grid) {
      for (let i = 0; i < 256; i += size) {
        ctx.fillStyle = `hsl(${background} / 0.45)`
        ctx.fillRect(i, 0, 2, 256)
        ctx.fillRect(0, i, 256, 2)
        ctx.fillStyle = `hsl(${foreground} / 0.55)`
        ctx.fillRect(i, 0, 1, 256)
        ctx.fillRect(0, i, 256, 1)
      }
    }
    return canvas
  }
}

export function WorldNavigation({
  map,
  navigate,
  dimension,
  seed,
  zoom,
  grid,
  slime,
  setGrid,
  setSlime,
}: Navigation & {
  dimension: number
  seed: bigint | null
  zoom: number
  grid: boolean
  slime: boolean
  setGrid: (value: boolean) => void
  setSlime: (value: boolean) => void
}) {
  const { t } = useI18n()
  const [input, setInput] = useState({ dimension, value: '' })
  const value = input.dimension === dimension ? input.value : ''
  const target = parseCoordinates(value)
  const label = t(`${prefix}.jump`)
  const visible = zoom >= 0
  useEffect(() => {
    if (!visible || (!grid && !slime)) return
    const layer = new ChunkLayer(grid, slime ? seed : null, getComputedStyle(map.getContainer()))
    layer.addTo(map)
    return () => {
      layer.remove()
    }
  }, [grid, map, seed, slime, visible])

  return (
    <section className="space-y-3 p-4">
      <h3 className="flex items-center gap-2 text-sm font-medium">
        <Compass className="h-4 w-4 text-muted-foreground" />
        {t(`${prefix}.coords`)}
      </h3>
      <form
        className="flex gap-1.5"
        onSubmit={(e) => {
          e.preventDefault()
          if (target) navigate(target)
        }}
      >
        <Input
          className="h-8 min-w-0 text-xs tabular-nums"
          value={value}
          placeholder="X, Z"
          maxLength={48}
          aria-label={t(`${prefix}.coords`)}
          aria-invalid={!!value && !target}
          onChange={(e) => setInput({ dimension, value: e.target.value })}
        />
        <Tooltip content={label}>
          <Button
            size="icon"
            className="h-8 w-8 shrink-0"
            type="submit"
            aria-label={label}
            disabled={!target}
          >
            <Navigation />
          </Button>
        </Tooltip>
      </form>
      {value && !target && (
        <p className="text-xs text-destructive">{t(`${prefix}.invalidCoords`)}</p>
      )}
      <label className="flex cursor-pointer items-center justify-between gap-2 text-sm">
        <span className="flex items-center gap-2">
          <Grid2X2 className="h-4 w-4 text-muted-foreground" />
          {t(`${prefix}.grid`)}
        </span>
        <Switch aria-label={t(`${prefix}.grid`)} checked={grid} onCheckedChange={setGrid} />
      </label>
      {seed !== null && (
        <label className="flex cursor-pointer items-center justify-between gap-2 text-sm">
          <span className="flex items-center gap-2">
            <span className="h-4 w-4 rounded border-2 border-primary bg-primary/40" />
            {t(`${prefix}.slime`)}
          </span>
          <Switch aria-label={t(`${prefix}.slime`)} checked={slime} onCheckedChange={setSlime} />
        </label>
      )}
      {(grid || slime) && !visible && (
        <p className="text-xs text-muted-foreground">{t(`${prefix}.gridZoom`)}</p>
      )}
    </section>
  )
}

export function BiomeLegend({
  map,
  layer,
  palette,
  navigate,
}: Navigation & {
  layer: CachedTileLayer
  palette: BiomePalette
}) {
  const { t, lang } = useI18n()
  const [areas, setAreas] = useState<BiomeArea[]>([])
  const listRef = useAnimatedList<HTMLDivElement>()
  useEffect(() => {
    function update() {
      setAreas(layer.biomeAreas(map))
    }
    update()
    layer.on('load', update)
    map.on('moveend', update)
    return () => {
      layer.off('load', update)
      map.off('moveend', update)
    }
  }, [map, layer])
  return (
    <section className="space-y-2 p-4">
      <h3 className="flex items-center gap-2 text-sm font-medium">
        <Trees className="h-4 w-4 text-muted-foreground" />
        {t(`${prefix}.biomes`)}
      </h3>
      <p className="text-xs leading-relaxed text-muted-foreground">{t(`${prefix}.biomeHint`)}</p>
      <div ref={listRef} className="max-h-44 overflow-y-auto">
        {areas.map(({ id, share, x, z }) => {
          const [name, color] = palette[id]
          return (
            <button
              type="button"
              key={id}
              data-key={id}
              className="anim-row flex w-full items-center gap-2 rounded-md px-1.5 py-1.5 text-left text-xs hover:bg-accent disabled:opacity-50"
              disabled={!validColumn({ x, z })}
              onClick={() => navigate({ x, z })}
            >
              <span
                className="h-3 w-3 shrink-0 rounded-sm border border-foreground/20"
                style={{ backgroundColor: `rgb(${color.join(',')})` }}
              />
              <span className="min-w-0 flex-1 break-words">{t(`${prefix}.biome.${name}`)}</span>
              <span className="tabular-nums text-muted-foreground">
                {share < 0.001
                  ? '<0.1%'
                  : share.toLocaleString(lang, { style: 'percent', maximumFractionDigits: 1 })}
              </span>
            </button>
          )
        })}
      </div>
    </section>
  )
}
