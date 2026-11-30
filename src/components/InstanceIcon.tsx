// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { cn } from '../lib/utils.ts'

const ICON_NAMES = [
  'Grass', 'GrassPath', 'CobbleStone', 'GoldBlock', 'RedstoneBlock',
  'RedstoneLampOn', 'RedstoneLampOff', 'CommandBlock', 'Anvil', 'Egg',
  'Fabric', 'Quilt', 'NeoForge', 'OptiFabric', 'LabyMod', 'Cleanroom',
  'TNT',
] as const

export type InstanceIconName = typeof ICON_NAMES[number]

const LOADER_ICONS: Record<string, InstanceIconName> = {
  forge: 'Anvil',
  neoforge: 'NeoForge',
  fabric: 'Fabric',
  legacyfabric: 'Fabric',
  quilt: 'Quilt',
  optifabric: 'OptiFabric',
  labymod: 'LabyMod',
  cleanroom: 'Cleanroom',
  babric: 'Fabric',
}

export function getDefaultIcon(loader?: string | null): InstanceIconName {
  if (loader && LOADER_ICONS[loader.toLowerCase()]) return LOADER_ICONS[loader.toLowerCase()]
  return 'Grass'
}

interface InstanceIconProps {
  icon: string | null | undefined
  iconData?: string | null | undefined
  loader?: string | null
  className?: string
  imgClassName?: string
}

export function InstanceIcon({ icon, iconData, loader, className, imgClassName }: InstanceIconProps) {
  // 内置图标优先于图片图标：图片（PCL Logo.png / 整合包 icon.png / 用户上传）保留在
  // iconData，取消内置选择后即可切回，不会因为切换过图标而永久丢失（issue #411）。
  const name = icon?.replace(/\.png$/i, '')
  const src = name
    ? `/instances-icons/${name}.png`
    : iconData?.startsWith('data:image/')
      ? iconData
      : `/instances-icons/${getDefaultIcon(loader)}.png`
  return (
    <div className={cn('flex items-center justify-center overflow-hidden', className)}>
      <img src={src} alt="" className={cn('h-full w-full object-cover', imgClassName)} />
    </div>
  )
}

export { ICON_NAMES }
