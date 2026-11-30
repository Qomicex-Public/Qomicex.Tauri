// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useState, useEffect } from 'react'
import { useNavigate } from 'react-router-dom'
import { Box, Gamepad2, Cpu, MemoryStick } from 'lucide-react'
import { MorphIcon } from 'morphicons/react'
import { useRunningActions } from '../contexts/RunningContext.tsx'
import { useInstanceResourceUsage, useRunningInstances } from '../stores/runningStore.ts'
import { Button } from '../components/ui'
import { Card, CardContent } from '../components/ui'
import { PageHeader } from '../components/PageHeader.tsx'
import { PageShell } from '../components/PageShell.tsx'
import { useI18n } from '../i18n/index.tsx'

// 确认态只停留 4 秒：避免用户走开后回来误点结束进程。
const STOP_ICON = 'M5 5h14v14H5z'
const CONFIRM_ICON = 'M5 13l4 4L19 7'
const CONFIRM_TIMEOUT_MS = 4000

function formatElapsed(startedAt: number, now: number, t: ReturnType<typeof useI18n>['t']): string {
  const sec = Math.floor((now - startedAt) / 1000)
  if (sec < 60) return t('running.timeSeconds', { count: sec })
  const min = Math.floor(sec / 60)
  if (min < 60) return t('running.timeMinutes', { count: min, sec: sec % 60 })
  const h = Math.floor(min / 60)
  return t('running.timeHours', { hours: h, mins: min % 60 })
}

/** 资源遥测每秒更新：只让这一小块重渲染，不牵连整页卡片。 */
function ResourceUsage({ instanceId }: { instanceId: string }) {
  const usage = useInstanceResourceUsage(instanceId)
  if (!usage) return null
  return (
    <div className="mt-2 flex items-center gap-3 text-xs text-muted-foreground">
      <div className="flex items-center gap-1">
        <Cpu className="h-3 w-3" />
        <span>{usage.cpuUsage.toFixed(1)}%</span>
      </div>
      <div className="flex items-center gap-1">
        <MemoryStick className="h-3 w-3" />
        <span>{usage.memoryUsageMb.toFixed(0)} MB</span>
      </div>
    </div>
  )
}

export default function RunningInstances() {
  const { killInstance } = useRunningActions()
  const runningInstances = useRunningInstances()
  const navigate = useNavigate()
  const { t } = useI18n()
  const [now, setNow] = useState(Date.now())
  const [confirmingId, setConfirmingId] = useState<string | null>(null)

  useEffect(() => {
    if (runningInstances.length === 0) return
    const id = setInterval(() => setNow(Date.now()), 1000)
    return () => clearInterval(id)
  }, [runningInstances.length])

  useEffect(() => {
    if (!confirmingId) return
    const id = setTimeout(() => setConfirmingId(null), CONFIRM_TIMEOUT_MS)
    return () => clearTimeout(id)
  }, [confirmingId])

  // 实例退出后同一 id 可能立刻重启，确认态不能跨进程生命周期继承。
  useEffect(() => {
    if (confirmingId && !runningInstances.some((inst) => inst.instanceId === confirmingId)) setConfirmingId(null)
  }, [confirmingId, runningInstances])

  return (
    <PageShell className="overflow-y-auto p-8">
      <PageHeader
        title={t('running.title')}
        subtitle={runningInstances.length > 0 ? t('running.instancesRunning', { count: runningInstances.length }) : undefined}
      />

      {runningInstances.length === 0 ? (
        <div className="flex flex-1 flex-col items-center justify-center gap-4 text-muted-foreground">
          <div className="flex h-20 w-20 items-center justify-center rounded-2xl bg-muted/50">
            <Gamepad2 className="h-10 w-10 opacity-30" />
          </div>
          <p className="text-sm">{t('running.noRunningGame')}</p>
          <Button variant="outline" size="sm" onClick={() => navigate('/instances')}>
            <Box className="h-4 w-4" />{t('running.goToInstances')}
          </Button>
        </div>
      ) : (
        <div className="mt-6 grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
          {runningInstances.map(inst => (
            <Card key={inst.instanceId} className="overflow-hidden">
              <CardContent className="p-5">
                <div className="flex items-start justify-between">
                  <div className="flex-1 min-w-0">
                    <div className="flex items-center gap-2">
                      <span className="h-2.5 w-2.5 rounded-full bg-green-500 animate-pulse flex-shrink-0" />
                      <button
                        onClick={() => navigate(`/instances/${inst.instanceId}`)}
                        className="text-base font-semibold truncate hover:underline"
                      >
                        {inst.name}
                      </button>
                    </div>
                    <p className="mt-2 text-sm text-muted-foreground">
                      {t('running.runningFor', { time: formatElapsed(inst.startedAt, now, t) })}
                    </p>
                    {inst.processId && (
                      <p className="mt-1 text-xs text-muted-foreground/60">PID: {inst.processId}</p>
                    )}
                    <ResourceUsage instanceId={inst.instanceId} />
                  </div>
                  <Button
                    variant={confirmingId === inst.instanceId ? 'destructive' : 'outline'}
                    size="sm"
                    className="flex-shrink-0 text-muted-foreground hover:text-destructive hover:border-destructive/50"
                    onClick={() => {
                      if (confirmingId === inst.instanceId) {
                        setConfirmingId(null)
                        void killInstance(inst.instanceId)
                      } else {
                        setConfirmingId(inst.instanceId)
                      }
                    }}
                  >
                    <MorphIcon
                      icon={confirmingId === inst.instanceId ? CONFIRM_ICON : STOP_ICON}
                      className="h-3.5 w-3.5"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                      spring="snappy"
                      reducedMotion="user"
                    />
                    {confirmingId === inst.instanceId && t('common.confirm')}
                  </Button>
                </div>
              </CardContent>
            </Card>
          ))}
        </div>
      )}
    </PageShell>
  )
}
