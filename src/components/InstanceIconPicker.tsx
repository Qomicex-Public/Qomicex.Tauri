// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useRef, useState, type KeyboardEvent, type RefObject } from 'react'
import { ImagePlus } from 'lucide-react'
import { cn, Popover, Tooltip } from './ui'
import { useI18n } from '../i18n/index.tsx'
import { ICON_NAMES, InstanceIcon, type InstanceIconName } from './InstanceIcon.tsx'

export interface InstanceIconSelection {
  icon: string | null
  iconData?: string | null
}

interface InstanceIconPickerProps extends InstanceIconSelection {
  loader?: string | null
  versionType?: string | null
  onChange: (selection: InstanceIconSelection) => void
  onFile: (file: File | undefined) => void
  pickSeqRef?: RefObject<number>
}

const tileClass = (selected: boolean) =>
  cn(
    'relative flex shrink-0 items-center justify-center overflow-hidden rounded-xl border outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-popover',
    selected
      ? 'border-primary bg-primary/10 ring-1 ring-primary/30'
      : 'border-border/60 bg-muted/20 hover:border-primary/40 hover:bg-muted/40',
  )

export function InstanceIconPicker({
  icon,
  iconData,
  loader,
  versionType,
  onChange,
  onFile,
  pickSeqRef,
}: InstanceIconPickerProps) {
  const { t } = useI18n()
  const [open, setOpen] = useState(false)
  const fileRef = useRef<HTMLInputElement>(null)
  const triggerRef = useRef<HTMLButtonElement>(null)
  const panelRef = useRef<HTMLDivElement>(null)
  const hasImage = icon == null && !!iconData?.startsWith('data:image/')

  useEffect(() => {
    if (!open) return
    const frame = requestAnimationFrame(() => {
      panelRef.current?.querySelector<HTMLButtonElement>('button[aria-pressed="true"]')?.focus()
    })
    return () => cancelAnimationFrame(frame)
  }, [open])

  const close = () => {
    setOpen(false)
    triggerRef.current?.focus()
  }

  const select = (name: InstanceIconName | null) => {
    if (pickSeqRef) pickSeqRef.current += 1
    onChange({ icon: name })
    close()
  }

  const handleKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === 'Escape') {
      e.preventDefault()
      e.stopPropagation()
      close()
      return
    }
    if (!['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'].includes(e.key)) return
    const buttons = Array.from(panelRef.current?.querySelectorAll<HTMLButtonElement>('button') ?? [])
    const current = buttons.indexOf(document.activeElement as HTMLButtonElement)
    if (current === -1) return
    e.preventDefault()
    const step = e.key === 'ArrowLeft' || e.key === 'ArrowUp' ? -1 : 1
    buttons[(current + step + buttons.length) % buttons.length]?.focus()
  }

  return (
    <div>
      <Popover
        open={open}
        onOpenChange={setOpen}
        align="center"
        width={340}
        arrow
        constrainHeight
        contentClassName="rounded-2xl p-4 shadow-2xl"
        trigger={
          <Tooltip content={t('instanceDetail.settingsTab.instanceIcon')}>
            <button
              ref={triggerRef}
              type="button"
              aria-label={t('instanceDetail.settingsTab.instanceIcon')}
              aria-haspopup="dialog"
              aria-expanded={open}
              data-testid="instance-icon-trigger"
              className={cn(
                'flex h-12 w-12 items-center justify-center rounded-xl border border-input bg-background/60 p-1.5 shadow-sm outline-none transition-colors hover:border-primary/40 hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring',
                open && 'border-primary/50 bg-primary/5',
              )}
            >
              <InstanceIcon
                icon={icon}
                iconData={iconData}
                loader={loader}
                versionType={versionType}
                className="h-full w-full rounded-lg"
              />
            </button>
          </Tooltip>
        }
      >
        <div
          ref={panelRef}
          role="dialog"
          aria-label={t('instanceDetail.settingsTab.instanceIcon')}
          data-testid="instance-icon-panel"
          className="space-y-4"
          onKeyDown={handleKeyDown}
        >
          <section>
            <p className="text-xs font-medium text-muted-foreground">
              {t('instanceDetail.settingsTab.defaultIcon')}
            </p>
            <div className="mt-2 flex">
              <button
                type="button"
                aria-label={t('instanceDetail.settingsTab.defaultIcon')}
                aria-pressed={icon == null}
                onClick={() => select(null)}
                className={cn(tileClass(icon == null), 'h-14 w-14')}
              >
                <InstanceIcon
                  icon={null}
                  iconData={iconData}
                  loader={loader}
                  versionType={versionType}
                  className="h-10 w-10 rounded-lg"
                />
              </button>
            </div>
          </section>
          <section>
            <p className="text-xs font-medium text-muted-foreground">
              {t('instanceDetail.settingsTab.builtinIcons')}
            </p>
            <div className="mt-2 grid grid-cols-6 gap-2">
              {ICON_NAMES.map((name) => (
                <button
                  key={name}
                  type="button"
                  aria-label={name}
                  aria-pressed={icon === name}
                  onClick={() => select(name)}
                  className={cn(tileClass(icon === name), 'h-11 w-11')}
                >
                  <InstanceIcon icon={name} className="h-8 w-8 rounded-lg" />
                </button>
              ))}
            </div>
          </section>
          <section>
            <p className="text-xs font-medium text-muted-foreground">
              {t('instanceDetail.settingsTab.customIcon')}
            </p>
            <div className="mt-2 flex">
              <button
                type="button"
                aria-label={t('instanceDetail.settingsTab.customIcon')}
                onClick={() => {
                  setOpen(false)
                  fileRef.current?.click()
                }}
                className={cn(tileClass(false), 'h-11 w-11', hasImage ? 'border-primary/40' : 'border-dashed')}
              >
                {hasImage ? (
                  <img src={iconData!} alt="" className="h-full w-full object-cover" />
                ) : (
                  <ImagePlus className="h-5 w-5 text-muted-foreground" />
                )}
              </button>
            </div>
          </section>
        </div>
      </Popover>
      <input
        ref={fileRef}
        type="file"
        accept="image/png,image/jpeg,image/webp,image/gif"
        className="hidden"
        onChange={(e) => {
          const file = e.target.files?.[0]
          e.target.value = ''
          onFile(file)
        }}
      />
    </div>
  )
}

export async function readInstanceIconFile(file: File): Promise<string> {
  if (file.size > 2 * 1024 * 1024) throw new Error('ICON_TOO_LARGE')
  const bitmap = await createImageBitmap(file)
  try {
    const side = Math.min(bitmap.width, bitmap.height)
    const canvas = document.createElement('canvas')
    canvas.width = 128
    canvas.height = 128
    const ctx = canvas.getContext('2d')
    if (!ctx) throw new Error('canvas 2d context unavailable')
    ctx.drawImage(
      bitmap,
      (bitmap.width - side) / 2,
      (bitmap.height - side) / 2,
      side,
      side,
      0,
      0,
      128,
      128,
    )
    return canvas.toDataURL('image/png')
  } finally {
    bitmap.close()
  }
}
