import { useEffect, useMemo, useState } from 'react'
import { api, subscribe } from '../api'
import type { DailyStats, Stats } from '../types'

// 参考平均键盘打字速度 60 字/分钟估算节省时间
const TYPING_CPM = 60

function toLocalDateKey(date: Date): string {
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`
}

function formatDurationParts(totalMinutes: number): { hours: number; minutes: number } {
  const rounded = Math.max(0, Math.round(totalMinutes))
  return { hours: Math.floor(rounded / 60), minutes: rounded % 60 }
}

function formatDurationText(totalMinutes: number): string {
  if (totalMinutes < 1) {
    const secs = Math.max(0, Math.round(totalMinutes * 60))
    return secs > 0 ? `${secs} 秒` : '0 分钟'
  }
  const { hours, minutes } = formatDurationParts(totalMinutes)
  if (hours > 0 && minutes > 0) return `${hours} 小时 ${minutes} 分钟`
  if (hours > 0) return `${hours} 小时`
  return `${minutes} 分钟`
}

interface HeatCell {
  key: string
  date: Date
  count: number
  chars: number
  level: 0 | 1 | 2 | 3 | 4
  future: boolean
}

function buildYearHeatmap(daily: Record<string, DailyStats>) {
  const today = new Date()
  today.setHours(0, 0, 0, 0)
  // 53 列 × 7 行（周日到周六），覆盖最近一年
  const end = new Date(today)
  end.setDate(end.getDate() + (6 - end.getDay()))
  const start = new Date(end)
  start.setDate(end.getDate() - (53 * 7 - 1))

  const allCounts = Object.values(daily)
    .map(d => d.count)
    .filter(c => c > 0)
  const maxCount = Math.max(1, ...allCounts)

  const weeks: HeatCell[][] = []
  const monthLabels: { col: number; label: string }[] = []
  let lastMonth = -1

  const cursor = new Date(start)
  for (let col = 0; col < 53; col++) {
    const week: HeatCell[] = []
    for (let row = 0; row < 7; row++) {
      const date = new Date(cursor)
      const key = toLocalDateKey(date)
      const future = date.getTime() > today.getTime()
      const entry = future ? undefined : daily[key]
      const count = entry?.count ?? 0
      const chars = entry?.chars ?? 0
      let level: 0 | 1 | 2 | 3 | 4 = 0
      if (count > 0) {
        const ratio = count / maxCount
        if (ratio >= 0.75) level = 4
        else if (ratio >= 0.45) level = 3
        else if (ratio >= 0.2) level = 2
        else level = 1
      }
      if (row === 0 && !future && date.getMonth() !== lastMonth) {
        monthLabels.push({ col, label: `${date.getMonth() + 1}月` })
        lastMonth = date.getMonth()
      }
      week.push({ key, date, count, chars, level, future })
      cursor.setDate(cursor.getDate() + 1)
    }
    weeks.push(week)
  }

  // 计算最近一年活跃天数、当前连续天数与最长连续天数
  let activeDays = 0
  let longestStreak = 0
  let running = 0
  const yearAgo = new Date(today)
  yearAgo.setDate(today.getDate() - 364)

  const probe = new Date(yearAgo)
  while (probe.getTime() <= today.getTime()) {
    const entry = daily[toLocalDateKey(probe)]
    if (entry && entry.count > 0) {
      activeDays++
      running++
      if (running > longestStreak) longestStreak = running
    } else {
      running = 0
    }
    probe.setDate(probe.getDate() + 1)
  }

  // 当前连续天数（今天有记录从今天算起；今天暂未用则从昨天算起）
  let currentStreak = 0
  const back = new Date(today)
  if (!daily[toLocalDateKey(back)]?.count) {
    back.setDate(back.getDate() - 1)
  }
  while (daily[toLocalDateKey(back)]?.count) {
    currentStreak++
    back.setDate(back.getDate() - 1)
  }

  return { weeks, monthLabels, activeDays, currentStreak, longestStreak }
}

export default function StatsPage() {
  const [stats, setStats] = useState<Stats>()
  const [error, setError] = useState('')

  function load() {
    void api
      .stats()
      .then(data => {
        setStats(data)
        setError('')
      })
      .catch(err => setError(String(err)))
  }

  useEffect(() => {
    load()
    return subscribe('history-changed', load)
  }, [])

  const computed = useMemo(() => {
    if (!stats) return null
    const recordingMins = stats.total_recording_ms / 60_000
    const cpm = recordingMins > 0.05 ? Math.round(stats.total_chars / recordingMins) : 0
    const speedRatio = cpm > 0 ? Math.max(1, cpm / TYPING_CPM) : 0
    const typingMins = stats.total_chars / TYPING_CPM
    const savedMins = Math.max(0, typingMins - recordingMins)
    const savedParts = formatDurationParts(savedMins)
    const heat = buildYearHeatmap(stats.daily)

    const todayKey = toLocalDateKey(new Date())
    const todayChars = stats.daily[todayKey]?.chars ?? 0
    const avgChars = stats.total_sessions > 0 ? Math.round(stats.total_chars / stats.total_sessions) : 0

    const topApps = Object.entries(stats.apps)
      .sort((a, b) => b[1] - a[1])
      .slice(0, 8)
    const appTotal = Object.values(stats.apps).reduce((acc, n) => acc + n, 0) || 1

    const topStyle = Object.entries(stats.styles).sort((a, b) => b[1] - a[1])[0]?.[0] ?? '—'

    return {
      recordingMins,
      cpm,
      speedRatio,
      savedMins,
      savedParts,
      heat,
      todayChars,
      avgChars,
      topApps,
      appTotal,
      topStyle,
    }
  }, [stats])

  if (error) {
    return <p className="inline-status error">{error}</p>
  }
  if (!stats || !computed) {
    return <p className="muted">正在加载统计…</p>
  }

  return (
    <div className="stats-page">
      {/* 顶部大字英雄区（对标闪电说统计页） */}
      <section className="stats-hero">
        <div className="stats-eyebrow">
          <span>预计节省时间</span>
          <span className="tip-badge" title="按平均键盘打字 60 字/分钟 对比实际口述耗时估算">
            i
          </span>
        </div>
        <div className="stats-big-time">
          {computed.savedParts.hours > 0 && (
            <>
              <strong>{computed.savedParts.hours}</strong>
              <span>小时</span>
            </>
          )}
          <strong>{computed.savedParts.minutes}</strong>
          <span>分钟</span>
        </div>
        <div className="stats-hero-sub">
          {computed.cpm > 0 ? (
            <p>
              口述 {computed.cpm} 字 / 分，约为打字的 {computed.speedRatio.toFixed(1)} 倍
            </p>
          ) : (
            <p>完成首次语音输入后即可统计口述速度与节省时间</p>
          )}
          <p>累计 {stats.total_chars.toLocaleString('zh-CN')} 字</p>
        </div>
      </section>

      <hr className="stats-divider" />

      {/* 使用活动热力图 */}
      <section className="stats-section">
        <div className="stats-section-head">
          <h2>使用活动</h2>
          <p>
            最近一年 · 活跃 {computed.heat.activeDays} 天 · 当前连续 {computed.heat.currentStreak} 天 · 最长连续{' '}
            {computed.heat.longestStreak} 天
          </p>
        </div>

        <div className="heatmap-scroll">
          <div className="heatmap-months">
            {computed.heat.monthLabels.map(m => (
              <span key={m.col} style={{ gridColumnStart: m.col + 1 }}>
                {m.label}
              </span>
            ))}
          </div>
          <div className="heatmap-grid" role="img" aria-label="最近一年语音输入活跃度热力图">
            {computed.heat.weeks.map((week, wi) => (
              <div className="heatmap-col" key={wi}>
                {week.map(cell => (
                  <span
                    key={cell.key}
                    className={
                      cell.future ? 'heat-cell future' : `heat-cell lv-${cell.level}`
                    }
                    title={
                      cell.future
                        ? ''
                        : cell.count > 0
                          ? `${cell.key}：${cell.count} 次听写，共 ${cell.chars} 字`
                          : `${cell.key}：无记录`
                    }
                  />
                ))}
              </div>
            ))}
          </div>
        </div>
      </section>

      {/* 核心数据两列汇总 */}
      <section className="stats-metrics-grid">
        <div className="metric-col">
          <h3>语音听写</h3>
          <div className="metric-row">
            <span>预计节省时间</span>
            <strong>{formatDurationText(computed.savedMins)}</strong>
          </div>
          <div className="metric-row">
            <span>输入字数</span>
            <strong>{stats.total_chars.toLocaleString('zh-CN')} 字</strong>
          </div>
          <div className="metric-row">
            <span>口述时长</span>
            <strong>{formatDurationText(computed.recordingMins)}</strong>
          </div>
          <div className="metric-row">
            <span>平均口述速度</span>
            <strong>{computed.cpm > 0 ? `${computed.cpm} 字 / 分` : '—'}</strong>
          </div>
        </div>

        <div className="metric-col">
          <h3>使用概览</h3>
          <div className="metric-row">
            <span>累计听写次数</span>
            <strong>{stats.total_sessions.toLocaleString('zh-CN')} 次</strong>
          </div>
          <div className="metric-row">
            <span>今日输入字数</span>
            <strong>{computed.todayChars.toLocaleString('zh-CN')} 字</strong>
          </div>
          <div className="metric-row">
            <span>平均单次字数</span>
            <strong>{computed.avgChars > 0 ? `${computed.avgChars} 字` : '—'}</strong>
          </div>
          <div className="metric-row">
            <span>最常用风格</span>
            <strong>{computed.topStyle}</strong>
          </div>
        </div>
      </section>

      {/* 常用应用 */}
      <section className="stats-section">
        <div className="stats-section-head">
          <h2>常用应用</h2>
          <p>按使用次数</p>
        </div>

        {computed.topApps.length === 0 ? (
          <p className="muted">完成听写后，这里会自动统计你在各软件中的使用分布。</p>
        ) : (
          <div className="top-apps-grid">
            {computed.topApps.map(([app, count]) => {
              const pct = Math.max(1, Math.round((count / computed.appTotal) * 100))
              return (
                <div className="app-stat-row" key={app}>
                  <div className="app-stat-left">
                    <span className="app-stat-icon" aria-hidden="true">
                      {app.slice(0, 1).toUpperCase()}
                    </span>
                    <span className="app-stat-name" title={app}>
                      {app}
                    </span>
                  </div>
                  <div className="app-stat-right">
                    <strong>{count} 次</strong>
                    <span>{pct}%</span>
                  </div>
                </div>
              )
            })}
          </div>
        )}
      </section>

      <p className="stats-footnote">基于本机保留统计，仅计成功完成的听写记录。</p>
    </div>
  )
}
