// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useLayoutEffect, useState } from 'react'
import { createPortal } from 'react-dom'
import L from 'leaflet'
import { Flag, Landmark, RotateCw, Trash2 } from 'lucide-react'
import { checkStructureChunks, probeBlock } from '../api/world-view.ts'
import { useI18n } from '../i18n/index.tsx'
import { blockAt, parsePins, teleportCommand, validColumn, type WorldPin } from '../lib/world-points.ts'
import type { StructureKind } from '../lib/world-structures.ts'
import type { CachedTileLayer } from '../lib/world-tile-layer.ts'
import { slimeChunk } from '../lib/world-seed.ts'
import type { WorldDimensionInfo, WorldInfo } from '../types/index.ts'
import { Button, Input, Select, SelectOption, Tooltip, useMessageBox } from './ui/index.ts'
import { CopyActionIcon } from './CopyActionIcon.tsx'

const prefix = 'instanceDetail.worldPreview'
const kinds: StructureKind[] = ['stronghold', 'village', 'monument', 'mansion']

export interface MapPoint {
  x: number
  z: number
  y?: number
  title?: string
  detail?: string
  kind?: StructureKind
  status?: 'confirmed' | 'candidate' | 'checkFailed'
}

interface Props {
  map: L.Map
  instanceId: string
  worldKey: string
  dim: WorldDimensionInfo
  ymax: number
  biomeLayer?: CachedTileLayer
  slimeSeed: bigint | null
  info: WorldInfo
  selected: MapPoint | null
  select: (point: MapPoint | null) => void
  onNavigate: () => void
}

export function WorldCopyButton({ value, label }: { value: string; label: string }) {
  const { t } = useI18n()
  const { notify } = useMessageBox()
  const [copied, setCopied] = useState(false)
  useEffect(() => {
    if (!copied) return
    const timer = window.setTimeout(() => setCopied(false), 800)
    return () => window.clearTimeout(timer)
  }, [copied])

  async function copy() {
    try {
      await navigator.clipboard.writeText(value)
      setCopied(true)
    } catch {
      notify(t('common.copyFailed'), 'error')
    }
  }

  return (
    <Tooltip content={copied ? t('common.copied') : label}>
      <Button size="icon" variant="ghost" className="h-7 w-7 shrink-0" aria-label={label} onClick={copy}>
        <CopyActionIcon copied={copied} />
      </Button>
    </Tooltip>
  )
}

export function WorldMapTools(props: Props) {
  const { map, dim, instanceId, selected, select, onNavigate } = props
  const { t } = useI18n()
  const { notify } = useMessageBox()
  const saveKey = encodeURIComponent(props.info.saveDir.replace(/\\/g, '/'))
  const storageKey = `qomicex:world-pins:${instanceId}:${saveKey}:${dim.id}`
  const [pins, setPins] = useState<WorldPin[] | null>(() => {
    try { return parsePins(localStorage.getItem(storageKey)) } catch { return null }
  })

  useEffect(() => {
    function choose(pos: L.LatLng) {
      const point = blockAt(pos)
      if (validColumn(point)) select(point)
    }
    function click(e: L.LeafletMouseEvent) { choose(e.latlng) }
    function key(e: L.LeafletKeyboardEvent) {
      if (e.originalEvent.key === 'Enter' && e.originalEvent.target === map.getContainer()) choose(map.getCenter())
    }
    map.on('click', click).on('keydown', key)
    return () => { map.off('click', click).off('keydown', key) }
  }, [map, select])

  useEffect(() => {
    const group = L.layerGroup().addTo(map)
    for (const { x, z, y, name } of pins ?? []) {
      const text = document.createElement('span')
      text.textContent = name
      L.circleMarker([-z - 0.5, x + 0.5], {
        radius: 7, color: 'hsl(var(--primary))', fillColor: 'hsl(var(--background))',
        fillOpacity: 1, weight: 3, bubblingMouseEvents: false,
      }).bindTooltip(text).on('click', () => select({ x, z, y })).addTo(group)
    }
    return () => { group.remove() }
  }, [map, pins, select])

  function save(pin: WorldPin | null) {
    if (!selected) return
    try {
      const next = parsePins(localStorage.getItem(storageKey)).filter((p) => p.x !== selected.x || p.z !== selected.z)
      if (pin) next.push(pin)
      localStorage.setItem(storageKey, JSON.stringify(next))
      setPins(next)
      select(null)
    } catch {
      notify(t(`${prefix}.pinError`), 'error')
    }
  }

  const existing = pins?.find((p) => p.x === selected?.x && p.z === selected?.z)
  return (
    <>
      {selected && (
        <PointPopup
          key={`${selected.x}:${selected.z}:${selected.kind ?? ''}:${selected.status ?? ''}:${selected.y ?? props.ymax}`}
          {...props} point={selected} pin={existing} save={save}
        />
      )}
      {pins?.length ? (
        <section className="space-y-2 p-4">
          <h3 className="flex items-center gap-2 text-sm font-medium">
            <Flag className="h-4 w-4 text-primary" />{t(`${prefix}.pins`)} · {pins.length}
          </h3>
          <Select value="" placeholder={t(`${prefix}.locatePin`)} onChange={(index) => {
            const { x, z, y } = pins[Number(index)]
            map.setView([-z, x], Math.max(2, map.getZoom()), { animate: false })
            select({ x, z, y })
            onNavigate()
          }}>
            {pins.map(({ name, x, z }, index) => (
              <SelectOption key={`${x}:${z}`} value={String(index)}>{name} · {x}, {z}</SelectOption>
            ))}
          </Select>
        </section>
      ) : pins === null && <p role="alert" className="p-4 text-xs text-destructive">{t(`${prefix}.pinError`)}</p>}
      {dim.id === 0 && <StructureLayer {...props} />}
    </>
  )
}

type PointProps = Props & { point: MapPoint; pin?: WorldPin; save: (pin: WorldPin | null) => void }

function PointPopup({ map, instanceId, worldKey, dim, ymax, select, point, pin, save, biomeLayer, slimeSeed }: PointProps) {
  const { t } = useI18n()
  const { x, z, kind, status } = point
  const checking = !!kind && !status
  const title = kind ? t(`${prefix}.${kind}`) : point.title
  const [name, setName] = useState(pin?.name ?? title?.slice(0, 64) ?? '')
  const [height, setHeight] = useState<number | null | undefined>(point.y)
  const [host] = useState(() => document.createElement('div'))
  const maxY = dim.maxY ?? 255
  const [biome, setBiome] = useState<string>()
  const cx = x >> 4
  const cz = z >> 4

  useEffect(() => {
    if (!biomeLayer) return
    function update() {
      setBiome(biomeLayer?.biomeAt(x, z, map.getZoom())?.[0])
    }
    update()
    biomeLayer.on('loading load', update)
    map.on('zoomend', update)
    return () => { biomeLayer.off('loading load', update); map.off('zoomend', update) }
  }, [biomeLayer, map, x, z])

  useLayoutEffect(() => {
    const popup = L.popup({ closeOnClick: false, autoPanPaddingTopLeft: [8, 64] })
      .setLatLng([-z - 0.5, x + 0.5]).setContent(host).openOn(map)
    const close = () => select(null)
    popup.on('remove', close)
    return () => { popup.off('remove', close).remove() }
  }, [map, host, x, z, select])

  useEffect(() => {
    if (checking || point.y !== undefined) return
    const controller = new AbortController()
    const { signal } = controller
    probeBlock(instanceId, worldKey, dim.id, x, z, ymax, maxY, signal).then((block) => {
      if (!signal.aborted) setHeight(block.y === null ? null : block.y + 1)
    }).catch(() => { if (!signal.aborted) setHeight(null) })
    return () => controller.abort()
  }, [checking, point.y, instanceId, worldKey, dim.id, x, z, ymax, maxY])

  const command = teleportCommand(x, height ?? undefined, z)
  return createPortal(
    <div className="w-56 space-y-2 text-xs" onKeyDown={(e) => {
      if (e.key !== 'Tab') e.stopPropagation()
      if (e.key === 'Escape') select(null)
    }}>
      {(title || pin) && <strong className="block truncate">{title ?? pin?.name}</strong>}
      {point.detail && <div className="truncate text-muted-foreground">{point.detail}</div>}
      <div className="text-muted-foreground">
        {t(`${prefix}.chunk`)} {cx}, {cz}
        {slimeSeed !== null && slimeChunk(slimeSeed, cx, cz) && ` · ${t(`${prefix}.slime`)}`}
      </div>
      {biome && <div>{t(`${prefix}.predicted`)} · {t(`${prefix}.biome.${biome}`)}</div>}
      {status && <div role="status" className="text-primary">{t(`${prefix}.${status}`)}</div>}
      <div className="flex items-center justify-between gap-1">
        {height === undefined || !command ? (
          <span role="status">X {x} · Z {z} · {t(command ? 'common.loading' : 'common.failed')}</span>
        ) : (
          <>
            <code className="select-text break-all">{command}</code>
            <WorldCopyButton value={command} label={t(`${prefix}.copyTeleport`)} />
          </>
        )}
      </div>
      <div className="text-muted-foreground">{t(`${prefix}.teleportHint`, { dim: dim.name })}</div>
      <form className="flex items-center gap-1" onSubmit={(e) => {
        e.preventDefault()
        if (height !== undefined && command) save({ x, z, y: height ?? undefined, name: name.trim() || `${x}, ${z}` })
      }}>
        <Input className="h-8 min-w-0 text-xs" aria-label={t(`${prefix}.pinName`)} placeholder={t(`${prefix}.pinName`)}
          value={name} disabled={checking} maxLength={64} onChange={(e) => setName(e.target.value)} />
        <Button size="sm" type="submit" className="h-8 shrink-0 px-2 text-xs" disabled={height === undefined || !command}>
          {pin ? t('common.save') : t(`${prefix}.addPin`)}
        </Button>
        {pin && (
          <Tooltip content={t('common.delete')}>
            <Button size="icon" type="button" variant="ghost" className="h-8 w-8 shrink-0 text-destructive"
              aria-label={t('common.delete')} onClick={() => save(null)}><Trash2 /></Button>
          </Tooltip>
        )}
      </form>
    </div>, host,
  )
}

type Candidate = { x: number; z: number; distance: number; status?: 'confirmed' | 'candidate' }

function StructureLayer({ map, info, instanceId, worldKey, selected, select, onNavigate }: Props) {
  const { t } = useI18n()
  const [query, setQuery] = useState<{ kind: StructureKind; x: number; z: number } | null>(null)
  const [results, setResults] = useState<Candidate[]>([])
  const [state, setState] = useState<'loading' | 'ready' | 'failed'>('loading')
  const generation = info.structureGeneration
  const legacy = generation?.era === 'legacy'

  function search(kind?: StructureKind) {
    select(null)
    setResults([])
    setState('loading')
    setQuery(kind ? { kind, ...blockAt(map.getCenter()) } : null)
  }

  useEffect(() => {
    if (!query || !generation) return
    const controller = new AbortController()
    const { signal } = controller
    const { kind, x, z } = query
    import('../lib/world-structures.ts').then(async ({ byDistance, structurePlacements, predictStructures }) => {
      if (signal.aborted) return
      const points = structurePlacements(kind, info.worldSeed, x, z, generation.era)
      if (kind === 'stronghold' && generation.era !== 'legacy') {
        setResults(byDistance(points, x, z))
      } else {
        const checked = await checkStructureChunks(instanceId, worldKey, kind, points, signal)
        if (signal.aborted) return
        setResults(predictStructures(kind, info.worldSeed, x, z, generation, checked))
      }
      setState('ready')
    }).catch(() => { if (!signal.aborted) setState('failed') })
    return () => controller.abort()
  }, [generation, info.worldSeed, instanceId, worldKey, query])

  useEffect(() => {
    if (!query || !results.length) return
    const { kind } = query
    const group = L.layerGroup().addTo(map)
    function draw() {
      group.clearLayers()
      const bounds = map.getBounds().pad(0.25)
      for (const p of results) {
        const pos: L.LatLngTuple = [-p.z - 0.5, p.x + 0.5]
        if (!bounds.contains(pos)) continue
        const confirmed = p.status === 'confirmed'
        if (!confirmed && kind === 'stronghold') {
          L.rectangle([[pos[0] - 112, pos[1] - 112], [pos[0] + 112, pos[1] + 112]], {
            color: 'hsl(var(--primary))', weight: 1, dashArray: '4 3', fillOpacity: 0.05, interactive: false,
          }).addTo(group)
        }
        L.circleMarker(pos, {
          radius: 9, weight: 3, dashArray: confirmed ? undefined : '4 3',
          color: confirmed ? 'hsl(var(--primary))' : 'hsl(var(--foreground))',
          fillColor: 'hsl(var(--background))', fillOpacity: 0.7, bubblingMouseEvents: false,
        }).on('click', () => select({ kind, ...p })).addTo(group)
      }
    }
    draw()
    map.on('moveend', draw)
    return () => { map.off('moveend', draw); group.remove() }
  }, [map, query, results, select])

  useEffect(() => {
    if (!query || !selected || selected.kind !== query.kind || selected.status) return
    const { kind } = query
    const { x, z } = selected
    const controller = new AbortController()
    const { signal } = controller
    checkStructureChunks(instanceId, worldKey, kind, [{ x, z }], signal).then(([start]) => {
      if (signal.aborted) return
      if (!start) {
        setResults((prev) => prev.filter((p) => p.x !== x || p.z !== z))
        select(null)
        return
      }
      const { x: sx, z: sz, confirmed } = start
      const checked: Candidate = {
        x: sx, z: sz, status: confirmed ? 'confirmed' : 'candidate',
        distance: Math.hypot(sx - query.x, sz - query.z),
      }
      setResults((prev) => prev.map((p) => p.x === x && p.z === z ? checked : p)
        .sort((a, b) => a.distance - b.distance))
      if (sx !== x || sz !== z) map.panTo([-sz, sx], { animate: false })
      select({ kind, ...checked })
    }).catch(() => {
      if (!signal.aborted) select({ ...selected, status: 'checkFailed' })
    })
    return () => controller.abort()
  }, [instanceId, worldKey, map, query, selected, select])

  return (
    <section className="space-y-2 p-4">
      <h3 className="flex items-center gap-2 text-sm font-medium">
        <Landmark className="h-4 w-4 text-muted-foreground" />{t(`${prefix}.structures`)}
      </h3>
      {(!info.worldSeed && !legacy) || !info.canPredictStructures || !generation ? (
        <p className="text-xs text-muted-foreground">{t(`${prefix}.${info.worldSeed ? 'unsupported' : 'seedUnknown'}`)}</p>
      ) : (
        <>
          <Select value={query?.kind ?? 'off'} onChange={(value) => search(kinds.find((k) => k === value))}>
            <SelectOption value="off">{t('common.disabled')}</SelectOption>
            {kinds.map((k) => <SelectOption key={k} value={k}>{t(`${prefix}.${k}`)}</SelectOption>)}
          </Select>
          {query && (
            <>
              <div className="flex items-center gap-1">
                <Select className="min-w-0 flex-1" value="" disabled={!results.length}
                  placeholder={state === 'ready' ? t(`${prefix}.candidates`, { count: results.length }) : t(`common.${state}`)}
                  onChange={(index) => {
                    const p = results[Number(index)]
                    map.setView([-p.z, p.x], query.kind === 'stronghold' ? 0 : 1, { animate: false })
                    select({ kind: query.kind, ...p })
                    onNavigate()
                  }}>
                  {results.map(({ x, z, distance, status }, index) => (
                    <SelectOption key={`${x}:${z}`} value={String(index)}>
                      X {x} · Z {z} · {Math.round(distance)} m{status === 'confirmed' && ` · ${t(`${prefix}.confirmed`)}`}
                    </SelectOption>
                  ))}
                </Select>
                <Tooltip content={t(`${prefix}.searchHere`)}>
                  <Button size="icon" variant="ghost" className="h-8 w-8 shrink-0" aria-label={t(`${prefix}.searchHere`)}
                    onClick={() => search(query.kind)}><RotateCw /></Button>
                </Tooltip>
              </div>
              <p className="text-xs leading-relaxed text-muted-foreground">
                {legacy || (generation.era === 'classic' && query.kind !== 'stronghold')
                  ? t(`${prefix}.recordedOnly`)
                  : t(`${prefix}.${query.kind === 'stronghold' ? 'strongholdHint' : 'predictionHint'}`)}
              </p>
            </>
          )}
        </>
      )}
    </section>
  )
}
