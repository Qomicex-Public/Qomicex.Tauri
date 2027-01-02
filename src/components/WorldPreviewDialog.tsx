// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useId, useMemo, useRef, useState } from 'react'
import L from 'leaflet'
import 'leaflet/dist/leaflet.css'
import './world-preview.css'
import {
  Box, Crosshair, Layers, LoaderCircle, LocateFixed, Map as MapIcon, MapPin,
  Minus, PanelRight, Plus, RotateCw, SlidersHorizontal, TriangleAlert, Trees,
} from 'lucide-react'
import {
  Button, cn, Dialog, DialogBody, DialogHeader, DialogTitle, Select, SelectOption,
  Switch, Tooltip,
} from './ui/index.ts'
import { ContentTransition } from './ContentTransition.tsx'
import { WorldCopyButton, WorldMapTools, type MapPoint } from './WorldMapTools.tsx'
import { BiomeLegend, WorldNavigation } from './WorldSeedTools.tsx'
import { blockAt } from '../lib/world-points.ts'
import { parseWorldSeed, slimeChunk } from '../lib/world-seed.ts'
import { useDelayedFlag } from '../hooks/useDelayedFlag.ts'
import { useI18n } from '../i18n/index.tsx'
import {
  openWorld, closeWorld, tileUrlTemplate, worldKeyOf, probeBlock, biomeTileUrl,
  DEFAULT_RENDER_FLAGS, type RenderFlags,
} from '../api/world-view.ts'
import { readMotion } from '../lib/motion.ts'
import { CachedTileLayer } from '../lib/world-tile-layer.ts'
import type { WorldInfo, WorldBlockInfo, WorldDimensionInfo } from '../types/index.ts'

const MIN_ZOOM = 0
const SEED_MIN_ZOOM = -4
const MAX_ZOOM = 4
const WIDE = '(min-width: 768px)'
const worldSessionOwners = new Map<string, symbol>()

interface Props {
  open: boolean
  instanceId: string
  /** 存档目录名（API 路径用）。 */
  saveName: string
  /** 存档绝对路径（生成瓦片缓存键）。 */
  savePath: string
  onClose: () => void
}

export default function WorldPreviewDialog({ open, instanceId, saveName, savePath, onClose }: Props) {
  const { t } = useI18n()
  const [world, setWorld] = useState<{ key: string; info: WorldInfo } | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [retry, setRetry] = useState(0)
  const [expanded, setExpanded] = useState(false)
  const panelId = useId()
  const panelLabel = expanded ? t('layout.sidebar.collapse') : t('layout.sidebar.expand')

  useEffect(() => {
    if (!open) return
    const wide = window.matchMedia(WIDE)
    const resize = () => setExpanded(wide.matches)
    resize()
    wide.addEventListener('change', resize)
    return () => wide.removeEventListener('change', resize)
  }, [open])

  useEffect(() => {
    if (!open) return
    let cancelled = false
    setError(null)
    setWorld(null)
    const key = worldKeyOf(savePath)
    const ownerKey = `${instanceId}\0${key}`
    const owner = Symbol(ownerKey)
    worldSessionOwners.set(ownerKey, owner)
    const pending = openWorld(instanceId, saveName, key)
    pending.then(
      (result) => { if (!cancelled) setWorld(result) },
      (e) => { if (!cancelled) setError(e instanceof Error ? e.message : String(e)) },
    )
    return () => {
      cancelled = true
      // 解析结束后后端才创建会话；同一存档已重新打开时不能误关新会话。
      pending.then(
        () => {
          if (worldSessionOwners.get(ownerKey) !== owner) return
          worldSessionOwners.delete(ownerKey)
          return closeWorld(instanceId, key)
        },
        () => {
          if (worldSessionOwners.get(ownerKey) === owner) worldSessionOwners.delete(ownerKey)
        },
      ).catch(() => {})
    }
  }, [open, instanceId, saveName, savePath, retry])

  const info = world?.info
  const first = info?.dimensions.find((d) => d.hasData && d.id === info.player?.dimension)
    ?? info?.dimensions.find((d) => d.hasData) ?? info?.dimensions[0]

  return (
    <Dialog open={open} onClose={onClose} className="flex w-11/12 max-w-6xl flex-col !overflow-hidden">
      <DialogHeader onClose={onClose} closeLabel={t('common.close')} className="shrink-0 gap-2 px-4 py-3 [&>div]:min-w-0">
        <div className="flex items-center gap-3">
          <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-primary/10 text-primary">
            <MapIcon className="h-5 w-5" />
          </span>
          <DialogTitle className="min-w-0 flex-1 truncate leading-normal">
            {t('instanceDetail.worldPreview.title', { name: info?.levelName || saveName })}
          </DialogTitle>
          {info && (
            <div className="hidden items-center gap-4 text-xs tabular-nums text-muted-foreground lg:flex">
              <span>{t('instanceDetail.worldPreview.dimensionCount', { count: info.dimensions.length })}</span>
              <span>{t('instanceDetail.worldPreview.mappedBlocks', { count: info.paletteMappedBlocks })}</span>
            </div>
          )}
          {first && (
            <Tooltip content={panelLabel} side="bottom">
              <Button
                size="icon"
                variant="ghost"
                className={cn('h-8 w-8', expanded && 'bg-primary/10 text-primary')}
                aria-label={panelLabel}
                aria-expanded={expanded}
                aria-controls={panelId}
                onClick={() => setExpanded(!expanded)}
              >
                <PanelRight />
              </Button>
            </Tooltip>
          )}
        </div>
      </DialogHeader>
      <DialogBody className="h-preview-lg min-h-0 !p-0">
        <ContentTransition
          loading={!world && error === null}
          mode="overlay"
          className="h-full [&>div]:h-full"
          skeleton={
            <div className="world-map-surface grid h-full place-items-center">
              <span role="status" className="glass-surface flex items-center gap-2 rounded-full border bg-popover px-4 py-2 text-sm text-popover-foreground shadow-sm">
                <LoaderCircle aria-hidden className="h-4 w-4 animate-spin text-primary motion-reduce:animate-none" />
                {t('instanceDetail.worldPreview.parsing')}
              </span>
            </div>
          }
        >
          {world && first ? (
            <WorldMap
              instanceId={instanceId}
              worldKey={world.key}
              info={world.info}
              first={first}
              expanded={expanded}
              panelId={panelId}
              onNavigate={() => { if (!window.matchMedia(WIDE).matches) setExpanded(false) }}
            />
          ) : (
            <div role="status" className="flex h-full flex-col items-center justify-center gap-3 p-6 text-center">
              <TriangleAlert className="h-6 w-6 shrink-0 text-muted-foreground" />
              <p className="max-w-lg overflow-y-auto break-all text-sm">{error || t('common.noData')}</p>
              <Button size="sm" variant="outline" onClick={() => setRetry((n) => n + 1)}>
                <RotateCw />
                {t('instanceDetail.worldPreview.retry')}
              </Button>
            </div>
          )}
        </ContentTransition>
      </DialogBody>
    </Dialog>
  )
}

interface MapProps {
  instanceId: string
  worldKey: string
  info: WorldInfo
  first: WorldDimensionInfo
  expanded: boolean
  panelId: string
  onNavigate: () => void
}

function defaultSample(dim: WorldDimensionInfo) {
  return Math.min(dim.maxY, Math.max(dim.minY, 64))
}

function WorldMap({ instanceId, worldKey, info, first, expanded, panelId, onNavigate }: MapProps) {
  const { t, lang } = useI18n()
  const mapDivRef = useRef<HTMLDivElement>(null)
  const [map, setMap] = useState<L.Map | null>(null)
  const [layer] = useState(() => new CachedTileLayer({
    minZoom: SEED_MIN_ZOOM, maxZoom: MAX_ZOOM, noWrap: true, maxConcurrent: 6,
    bounds: [[-30000000, -30000000], [30000000, 30000000]],
    keepBuffer: 3, updateWhenIdle: false, updateWhenZooming: true,
  }))
  const [dim, setDim] = useState(first)
  const [selected, setSelected] = useState<MapPoint | null>(null)
  const [ymax, setYmax] = useState(first.maxY ?? 255)
  const [predict, setPredict] = useState(false)
  const [sampleY, setSampleY] = useState(() => defaultSample(first))
  const [grid, setGrid] = useState(false)
  const [slime, setSlime] = useState(false)
  const seed = parseWorldSeed(info.worldSeed)
  const available = seed !== null && info.seedMap?.dimensions.includes(dim.id)
  const palette = available && predict ? info.seedMap?.palette : undefined
  const minZoom = palette ? SEED_MIN_ZOOM : MIN_ZOOM
  const slimeSeed = dim.id === 0 ? seed : null
  const [flags, setFlags] = useState<RenderFlags>(DEFAULT_RENDER_FLAGS)
  const [zoom, setZoom] = useState(1)
  const [loading, setLoading] = useState(false)
  const [tileError, setTileError] = useState(false)
  const showLoading = useDelayedFlag(loading)
  const waypoints = useMemo(() => info.waypoints.filter((w) => w.dimension === dim.id), [info, dim])
  const sources = useMemo(() => {
    const counts = new Map<string, number>()
    for (const { source } of waypoints) counts.set(source, (counts.get(source) ?? 0) + 1)
    return [...counts].map(([source, n]) => `${t(`instanceDetail.worldPreview.source.${source}`)} ${n}`).join(' · ')
  }, [waypoints, t])
  const markers = useRef<L.CircleMarker[]>([])
  const player = info.player
  const playerDim = info.dimensions.find((d) => d.id === player?.dimension)
  const maxY = dim.maxY ?? 255
  const template = palette
    ? biomeTileUrl(instanceId, worldKey, dim.id, sampleY)
    : tileUrlTemplate(instanceId, worldKey, dim.id, ymax, maxY, flags)

  useEffect(() => {
    const el = mapDivRef.current
    if (!el) return
    const { enabled } = readMotion()
    const view = L.map(el, {
      crs: L.CRS.Simple, minZoom: MIN_ZOOM, maxZoom: MAX_ZOOM, zoomSnap: 0.25,
      maxBounds: [[-30000000, -30000000], [30000000, 30000000]],
      zoomControl: false, attributionControl: false,
      zoomAnimation: enabled, fadeAnimation: enabled, inertia: enabled,
    })
    view.on('zoomend', () => setZoom(view.getZoom()))
    layer.on('loading', () => setLoading(true))
    layer.on('load', () => setLoading(false))
    const failed = new Set<HTMLElement>()
    layer.on('tileerror', ({ tile }) => {
      failed.add(tile)
      setTileError(true)
    })
    layer.on('tileunload', ({ tile }) => {
      if (failed.delete(tile) && !failed.size) setTileError(false)
    })
    const observer = new ResizeObserver(() => view.invalidateSize({ animate: false }))
    observer.observe(el)
    setMap(view)
    return () => {
      observer.disconnect()
      layer.off('loading load tileerror tileunload')
      view.remove()
      layer.clearCache()
    }
  }, [layer])

  useEffect(() => {
    if (!map) return
    const p = player?.dimension === dim.id ? player : null
    const center = p ?? waypoints[0]
    // CRS.Simple 的纬度向北为正，世界 Z 轴向南为正。
    map.setView(center ? [-center.z, center.x] : [0, 0], center ? 2 : 1, { animate: false })
    setZoom(map.getZoom())
    const group = L.layerGroup().addTo(map)
    markers.current = waypoints.map((wp) =>
      L.circleMarker([-wp.z, wp.x], {
        radius: 6, color: 'hsl(var(--background))', weight: 2, fillColor: wp.color, fillOpacity: 1,
        bubblingMouseEvents: false,
      })
        .on('click', () => setSelected({
          x: Math.floor(wp.x), y: Math.floor(wp.y), z: Math.floor(wp.z),
          title: wp.name, detail: `${wp.kind} · ${wp.source}`,
        }))
        .addTo(group),
    )
    if (p) {
      L.circleMarker([-p.z, p.x], {
        radius: 9, color: 'hsl(var(--background))', weight: 3,
        fillColor: 'hsl(var(--primary))', fillOpacity: 1, bubblingMouseEvents: false,
      })
        .on('click', () => setSelected({
          x: Math.floor(p.x), y: Math.floor(p.y), z: Math.floor(p.z), title: p.name,
          detail: `X=${p.x.toFixed(1)} Y=${p.y.toFixed(1)} Z=${p.z.toFixed(1)}`,
        }))
        .addTo(group)
    }
    return () => {
      group.remove()
      layer.remove()
    }
  }, [map, dim, player, waypoints, layer])

  useEffect(() => {
    if (!map) return
    if (map.getZoom() < minZoom) map.setZoom(minZoom, { animate: false })
    map.setMinZoom(minZoom)
    layer.setUrlTemplate(template, palette)
    if (!map.hasLayer(layer)) layer.addTo(map)
  }, [map, layer, template, minZoom, palette])

  function switchDim(next: WorldDimensionInfo) {
    if (next === dim) return
    setSelected(null)
    setDim(next)
    setYmax(next.maxY ?? 255)
    setSampleY(defaultSample(next))
    if (!info.seedMap?.dimensions.includes(next.id)) setPredict(false)
  }

  function navigate({ x, z }: MapPoint) {
    if (!map) return
    map.setView([-z - 0.5, x + 0.5], Math.max(1, map.getZoom()), { animate: false })
    setSelected({ x, z })
    onNavigate()
  }

  function locatePlayer() {
    if (!player || !playerDim || !map) return
    if (playerDim !== dim) switchDim(playerDim)
    else {
      map.closePopup()
      map.setView([-player.z, player.x], Math.max(2, zoom), { animate: false })
    }
    onNavigate()
  }

  function locateWaypoint(value: string) {
    const marker = markers.current[Number(value)]
    if (!map || !marker) return
    map.setView(marker.getLatLng(), Math.max(2, zoom), { animate: false })
    marker.fire('click')
    onNavigate()
  }

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="relative flex min-h-0 flex-1">
        <div className="world-map-surface min-w-0 flex-1 overflow-hidden">
          <div ref={mapDivRef} role="region" className="world-map absolute inset-0 z-0" aria-label={dim.name} aria-busy={loading} />
          <div className="absolute left-3 top-3 z-map flex max-w-full items-center gap-2 pr-6">
            <Select
              className="w-52 min-w-0 rounded-md bg-popover shadow-lg"
              value={String(dim.id)}
              onChange={(id) => {
                const next = info.dimensions.find((d) => d.id === Number(id))
                if (next) switchDim(next)
              }}
            >
              {info.dimensions.map((d) => (
                <SelectOption key={d.id} value={String(d.id)} icon={<Layers className="h-4 w-4 shrink-0 text-primary" />}>
                  {d.name} · {t('instanceDetail.worldPreview.chunks', { count: d.chunkCount.toLocaleString(lang) })}
                </SelectOption>
              ))}
            </Select>
            <Tooltip content={available ? t('instanceDetail.worldPreview.seedHint') :
              t(`instanceDetail.worldPreview.${seed === null ? 'seedUnknown' : 'seedUnavailable'}`)} side="bottom">
              <Button
                size="sm" variant="outline" disabled={!available}
                aria-pressed={!!palette} aria-label={t('instanceDetail.worldPreview.seedMap')}
                className={cn('shrink-0 bg-popover shadow-lg', palette && 'border-primary text-primary')}
                onClick={() => { setSelected(null); setPredict(!predict) }}
              >
                <Trees />
                <span className="hidden sm:inline">{t('instanceDetail.worldPreview.seedMap')}</span>
              </Button>
            </Tooltip>
            {showLoading && !tileError && (
              <span role="status" aria-label={t('common.loading')} className="glass-surface flex shrink-0 items-center gap-2 rounded-full border bg-popover p-2 text-xs text-popover-foreground shadow-sm md:px-3">
                <LoaderCircle aria-hidden className="h-4 w-4 animate-spin text-primary motion-reduce:animate-none" />
                <span className="hidden md:inline">{t('common.loading')}</span>
              </span>
            )}
            {tileError && (
              <Tooltip content={t('instanceDetail.worldPreview.retryTiles')} side="bottom">
                <Button
                  variant="outline" size="sm" className="shrink-0 rounded-full bg-popover shadow-sm"
                  aria-label={t('instanceDetail.worldPreview.retryTiles')} disabled={loading} onClick={() => layer.redraw()}
                >
                  <TriangleAlert />
                  {t('common.retry')}
                </Button>
              </Tooltip>
            )}
          </div>
          <div className="absolute bottom-3 left-3 z-map flex items-center gap-1 rounded-xl border bg-popover p-1 shadow-lg">
            <Tooltip content={t('instanceDetail.worldPreview.zoomOut')}>
              <Button
                size="icon" variant="ghost" className="h-8 w-8 text-foreground"
                aria-label={t('instanceDetail.worldPreview.zoomOut')}
                disabled={zoom <= minZoom} onClick={() => map?.zoomOut()}
              >
                <Minus />
              </Button>
            </Tooltip>
            <span className="w-12 text-center text-xs font-medium tabular-nums">
              {zoom < 0 ? `1:${(2 ** -zoom).toFixed(1).replace(/\.0$/, '')}` : `${(2 ** zoom).toLocaleString(lang, { maximumFractionDigits: 1 })}×`}
            </span>
            <Tooltip content={t('instanceDetail.worldPreview.zoomIn')}>
              <Button
                size="icon" variant="ghost" className="h-8 w-8 text-foreground"
                aria-label={t('instanceDetail.worldPreview.zoomIn')}
                disabled={zoom >= MAX_ZOOM} onClick={() => map?.zoomIn()}
              >
                <Plus />
              </Button>
            </Tooltip>
            {playerDim && (
              <>
                <span className="h-5 border-l" />
                <Tooltip content={`${t('instanceDetail.worldPreview.legendPlayer')} · ${playerDim.name}`}>
                  <Button
                    size="icon" variant="ghost" className="h-8 w-8 text-primary"
                    aria-label={t('instanceDetail.worldPreview.legendPlayer')} onClick={locatePlayer}
                  >
                    <LocateFixed />
                  </Button>
                </Tooltip>
              </>
            )}
          </div>
          {palette && (
            <div className="pointer-events-none absolute bottom-3 right-3 z-map rounded-lg border bg-popover px-2 py-1 text-xs shadow-sm">
              {t('instanceDetail.worldPreview.predicted')} · Y {sampleY}
            </div>
          )}
        </div>
        <aside
          id={panelId}
          className={cn(
            'absolute inset-y-0 right-0 z-map w-72 max-w-full shrink-0 divide-y divide-border overflow-y-auto overscroll-contain border-l bg-popover shadow-lg md:static md:bg-card/50 md:shadow-none',
            !expanded && 'hidden',
          )}
        >
          {map && (
            <WorldNavigation map={map} dimension={dim.id} seed={slimeSeed} zoom={zoom}
              grid={grid} slime={slime && slimeSeed !== null} setGrid={setGrid} setSlime={setSlime} navigate={navigate} />
          )}
          {palette && map && (
            <>
              <HeightSlice key={`sample:${dim.id}`} min={dim.minY} max={maxY} initial={sampleY}
                sample={defaultSample(dim)} onChange={setSampleY} />
              <BiomeLegend key={template} map={map} layer={layer} palette={palette} navigate={navigate} />
            </>
          )}
          {map && (
            <WorldMapTools
              key={`${instanceId}:${worldKey}:${dim.id}`} map={map} dim={dim} ymax={palette ? maxY : ymax}
              biomeLayer={palette ? layer : undefined} slimeSeed={slime ? slimeSeed : null}
              instanceId={instanceId} worldKey={worldKey} info={info} selected={selected}
              select={setSelected} onNavigate={onNavigate}
            />
          )}
          {!palette && <HeightSlice key={dim.id} min={dim.minY ?? 0} max={maxY} initial={ymax} onChange={setYmax} />}
          {!palette && <section className="space-y-3 p-4">
            <h3 className="flex items-center gap-2 text-sm font-medium">
              <SlidersHorizontal className="h-4 w-4 text-muted-foreground" />
              {t('instanceDetail.worldPreview.render')}
            </h3>
            {(['water', 'shading', 'altitude'] as const).map((key) => {
              const disabled = key === 'altitude' && !flags.shading
              const label = t(`instanceDetail.worldPreview.${key}Toggle`)
              return (
                <label key={key} className={cn('flex items-center justify-between gap-3 text-sm', disabled ? 'text-muted-foreground' : 'cursor-pointer')}>
                  {label}
                  <Switch
                    aria-label={label}
                    checked={flags[key]}
                    disabled={disabled}
                    onCheckedChange={(checked) => setFlags((prev) => ({ ...prev, [key]: checked }))}
                  />
                </label>
              )
            })}
          </section>}
          <section className="space-y-3 p-4">
            <div className="flex items-center justify-between gap-2">
              <h3 className="flex shrink-0 items-center gap-2 text-sm font-medium">
                <MapPin className="h-4 w-4 text-muted-foreground" />
                {t('instanceDetail.worldPreview.legendWaypoint')}
              </h3>
              {sources && (
                <Tooltip content={sources}>
                  <span className="truncate text-xs tabular-nums text-muted-foreground">{sources}</span>
                </Tooltip>
              )}
            </div>
            {waypoints.length ? (
              <Select value="" placeholder={t('common.goto')} onChange={locateWaypoint}>
                {waypoints.map((wp, index) => (
                  <SelectOption
                    key={`${wp.source}:${wp.name}:${wp.x}:${wp.y}:${wp.z}`}
                    value={String(index)}
                    icon={<span className="h-3 w-3 shrink-0 rounded-full border" style={{ backgroundColor: wp.color }} />}
                  >
                    {wp.name} · {t(`instanceDetail.worldPreview.source.${wp.source}`)}
                  </SelectOption>
                ))}
              </Select>
            ) : (
              <p className="text-xs text-muted-foreground">{t('instanceDetail.worldPreview.noWaypoints')}</p>
            )}
          </section>
          <div className="space-y-2 p-4 text-xs text-muted-foreground">
            {player && (
              <div className="flex items-center justify-between gap-2">
                <span>{t('instanceDetail.worldPreview.playerPos')}</span>
                <span className="select-text text-right tabular-nums text-foreground">
                  {player.x.toFixed(0)}, {player.y.toFixed(0)}, {player.z.toFixed(0)}
                </span>
              </div>
            )}
            <WorldSeed seed={info.worldSeed} />
          </div>
        </aside>
      </div>
      <MapReadout map={map} instanceId={instanceId} worldKey={worldKey} dim={dim}
        ymax={palette ? sampleY : ymax} biomeLayer={palette ? layer : undefined}
        grid={grid} slimeSeed={slime ? slimeSeed : null} version={info.seedMap?.version} />
    </div>
  )
}

function HeightSlice({ min, max, initial, sample, onChange }: {
  min: number; max: number; initial: number; sample?: number; onChange: (height: number) => void
}) {
  const { t } = useI18n()
  const [value, setValue] = useState(initial)
  const title = t(`instanceDetail.worldPreview.${sample === undefined ? 'heightSlice' : 'sampleHeight'}`)
  const reset = sample ?? max
  const full = sample === undefined ? t('instanceDetail.worldPreview.fullHeight') : `Y = ${sample}`
  const label = sample !== undefined ? `Y = ${value}` : value === max ? full : t('instanceDetail.worldPreview.ymaxValue', { value })

  // 滑块即时反馈，暂停拖动后才丢弃当前瓦片缓存。
  useEffect(() => {
    const timer = window.setTimeout(() => onChange(value), 150)
    return () => window.clearTimeout(timer)
  }, [value, onChange])

  return (
    <section className="space-y-2 p-4">
      <div className="flex items-center justify-between gap-2">
        <h3 className="flex items-center gap-2 text-sm font-medium">
          <Layers className="h-4 w-4 text-muted-foreground" />
          {title}
        </h3>
        <Tooltip content={full}>
          <Button
            size="sm" variant="ghost" className="h-7 gap-1 bg-primary/10 px-2 tabular-nums text-primary disabled:opacity-100"
            aria-label={full} disabled={value === reset} onClick={() => setValue(reset)}
          >
            {label}
            {value !== reset && <RotateCw />}
          </Button>
        </Tooltip>
      </div>
      <div className="space-y-1">
        <input
          type="range" min={min} max={max} value={value}
          aria-label={title} aria-valuetext={label}
          onChange={(e) => setValue(e.currentTarget.valueAsNumber)}
          className="w-full focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2"
        />
        <div className="flex justify-between text-xs tabular-nums text-muted-foreground">
          <span>{min}</span><span>{max}</span>
        </div>
      </div>
      <p className="text-xs leading-relaxed text-muted-foreground">{t(`instanceDetail.worldPreview.${sample === undefined ? 'heightHint' : 'seedHint'}`)}</p>
    </section>
  )
}

function WorldSeed({ seed }: { seed: string }) {
  const { t } = useI18n()
  const label = `${t('common.copy')} · ${t('instanceDetail.worldPreview.seed')}`

  return (
    <div className="flex items-center justify-between gap-2">
      <span>{t('instanceDetail.worldPreview.seed')}</span>
      {seed ? (
        <div className="flex min-w-0 items-center gap-1">
          <span className="select-text break-all tabular-nums text-foreground">{seed}</span>
          <WorldCopyButton value={seed} label={label} />
        </div>
      ) : <span>{t('instanceDetail.worldPreview.seedUnknown')}</span>}
    </div>
  )
}

interface ReadoutProps {
  map: L.Map | null
  instanceId: string
  worldKey: string
  dim: WorldDimensionInfo
  ymax: number
  grid: boolean
  slimeSeed: bigint | null
  biomeLayer?: CachedTileLayer
  version?: string
}

function MapReadout({ map, instanceId, worldKey, dim, ymax, grid, slimeSeed, biomeLayer, version }: ReadoutProps) {
  const { t } = useI18n()
  const [mouse, setMouse] = useState<{ x: number; z: number; block?: WorldBlockInfo } | null>(null)
  const maxY = dim.maxY ?? 255

  useEffect(() => {
    if (!map) return
    let point: { x: number; z: number } | null = null
    let timer: number | undefined
    function reset() {
      window.clearTimeout(timer)
      timer = undefined
      point = null
      setMouse(null)
    }
    function move(e: L.LeafletMouseEvent) {
      const { x, z } = blockAt(e.latlng)
      if (point?.x === x && point.z === z) return
      point = { x, z }
      setMouse(point)
      if (biomeLayer || timer !== undefined) return
      timer = window.setTimeout(async () => {
        timer = undefined
        const target = point
        if (!target) return
        const block = await probeBlock(instanceId, worldKey, dim.id, target.x, target.z, ymax, maxY).catch(() => null)
        if (block && point === target) setMouse({ ...target, block })
      }, 150)
    }
    function refresh() {
      if (point) setMouse({ ...point })
    }
    biomeLayer?.on('load', refresh)
    map.on('mousemove', move)
    map.on('mouseout movestart', reset)
    return () => {
      biomeLayer?.off('load', refresh)
      map.off('mousemove', move)
      map.off('mouseout movestart', reset)
      reset()
    }
  }, [map, instanceId, worldKey, dim.id, ymax, maxY, biomeLayer])

  const block = mouse?.block
  const biome = biomeLayer && map && mouse && biomeLayer.biomeAt(mouse.x, mouse.z, map.getZoom())
  const name = biome ? t(`instanceDetail.worldPreview.biome.${biome[0]}`) : block?.name || block?.id
  const cx = (mouse?.x ?? 0) >> 4
  const cz = (mouse?.z ?? 0) >> 4
  return (
    <div className="flex h-10 shrink-0 items-center gap-3 border-t px-4 text-xs tabular-nums text-muted-foreground">
      {mouse ? (
        <>
          <Crosshair className="hidden h-4 w-4 shrink-0 sm:block" />
          <span className="shrink-0 text-foreground">
            X {mouse.x} · Y {biomeLayer ? ymax : block?.y ?? '—'} · Z {mouse.z}
          </span>
          {name && (
            <span className="flex min-w-0 items-center gap-1.5 border-l pl-3">
              {biome && <span className="h-3 w-3 shrink-0 rounded-sm border" style={{ backgroundColor: `rgb(${biome[1].join(',')})` }} />}
              {!biome && <Box className="h-3.5 w-3.5 shrink-0" />}
              <span className="truncate">{name}{block?.id && block.id !== name && ` (${block.id})`}</span>
            </span>
          )}
          {(grid || slimeSeed !== null) && (
            <span className="hidden shrink-0 md:block">
              {t('instanceDetail.worldPreview.chunk')} {cx}, {cz}
              {slimeSeed !== null && slimeChunk(slimeSeed, cx, cz) && ` · ${t('instanceDetail.worldPreview.slime')}`}
            </span>
          )}
        </>
      ) : <span className="truncate">{t('instanceDetail.worldPreview.controlsHint')}</span>}
      <span className="ml-auto hidden shrink-0 font-medium text-foreground sm:block">
        {biomeLayer ? `Java ${version}` : ymax >= maxY ? t('instanceDetail.worldPreview.fullHeight') : t('instanceDetail.worldPreview.ymaxValue', { value: ymax })}
      </span>
    </div>
  )
}
