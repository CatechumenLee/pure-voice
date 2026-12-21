import { useEffect, useMemo, useRef, useState } from 'react'
import { api, subscribe } from '../api'
import type { History, Style } from '../types'

function formatDayLabel(ts: number): string {
  const date = new Date(ts * 1000)
  const now = new Date()
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime()
  const startOfItem = new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime()
  const diffDays = Math.round((startOfToday - startOfItem) / 86_400_000)
  if (diffDays === 0) return '今天'
  if (diffDays === 1) return '昨天'
  if (date.getFullYear() === now.getFullYear()) {
    return `${date.getMonth() + 1}月${date.getDate()}日`
  }
  return `${date.getFullYear()}年${date.getMonth() + 1}月${date.getDate()}日`
}

function formatClock(ts: number): string {
  const date = new Date(ts * 1000)
  return `${String(date.getHours()).padStart(2, '0')}:${String(date.getMinutes()).padStart(2, '0')}`
}

function formatSourceTitle(appName: string, windowTitle: string): string {
  const title = windowTitle.trim()
  if (!title) return ''
  // 去掉窗口标题末尾与 APP 名重复的后缀，突出文件名或页面名
  const cleaned = title
    .replace(/\s*[-–—]\s*(Visual Studio Code|Cursor|Windsurf|Google Chrome|Microsoft Edge|Kettu|Notepad|记事本)$/i, '')
    .trim()
  if (!cleaned || cleaned.toLowerCase() === appName.toLowerCase()) return ''
  return cleaned
}

export default function HistoryPage({
  styles,
  activeStyleName,
  hotkeyLabel,
}: {
  styles: Style[]
  activeStyleName: string
  hotkeyLabel: string
}) {
  const [items, setItems] = useState<History[]>([])
  const [query, setQuery] = useState('')
  const [appFilter, setAppFilter] = useState('all')
  const [expandedKey, setExpandedKey] = useState<string | null>(null)
  const [copiedKey, setCopiedKey] = useState<string | null>(null)
  const [confirmClear, setConfirmClear] = useState(false)
  const [notice, setNotice] = useState('')
  const topRef = useRef<HTMLDivElement>(null)

  function load() {
    void api
      .history()
      .then(list => setItems(list.slice().reverse()))
      .catch(error => setNotice(String(error)))
  }

  useEffect(() => {
    load()
    return subscribe('history-changed', load)
  }, [])

  const apps = useMemo(() => {
    const set = new Set<string>()
    for (const item of items) {
      if (item.app_name) set.add(item.app_name)
    }
    return Array.from(set).sort()
  }, [items])

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase()
    return items.filter(item => {
      if (appFilter !== 'all' && item.app_name !== appFilter) return false
      if (!q) return true
      return (
        item.text.toLowerCase().includes(q) ||
        item.raw.toLowerCase().includes(q) ||
        item.app_name.toLowerCase().includes(q) ||
        item.window_title.toLowerCase().includes(q)
      )
    })
  }, [items, query, appFilter])

  const grouped = useMemo(() => {
    const groups: { label: string; list: History[] }[] = []
    for (const item of filtered) {
      const label = formatDayLabel(item.at)
      const last = groups[groups.length - 1]
      if (last && last.label === label) {
        last.list.push(item)
      } else {
        groups.push({ label, list: [item] })
      }
    }
    return groups
  }, [filtered])

  function styleLabel(item: History): string {
    if (item.style_name) return item.style_name
    return styles.find(s => s.id === item.style)?.name ?? (item.style === 'none' ? '直接说' : item.style)
  }

  async function copy(item: History, key: string) {
    try {
      await navigator.clipboard.writeText(item.text)
      setCopiedKey(key)
      window.setTimeout(() => setCopiedKey(curr => (curr === key ? null : curr)), 1400)
    } catch {
      setNotice('无法写入剪贴板')
    }
  }

  async function removeOne(item: History) {
    try {
      await api.deleteHistory(item.id, item.at)
      setItems(prev => prev.filter(h => (item.id ? h.id !== item.id : h.at !== item.at)))
    } catch (error) {
      setNotice(String(error))
    }
  }

  async function clearAll() {
    if (!confirmClear) {
      setConfirmClear(true)
      window.setTimeout(() => setConfirmClear(false), 3000)
      return
    }
    try {
      await api.clearHistory()
      setItems([])
      setConfirmClear(false)
    } catch (error) {
      setNotice(String(error))
    }
  }

  return (
    <div className="history-page" ref={topRef}>
      <div className="history-toolbar">
        <div className="history-search">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" aria-hidden="true">
            <circle cx="11" cy="11" r="7" />
            <path d="m20 20-3.5-3.5" />
          </svg>
          <input
            value={query}
            placeholder="搜索历史文字、应用或文件名…"
            onChange={e => setQuery(e.target.value)}
          />
          {query && (
            <button type="button" className="clear-x" onClick={() => setQuery('')} aria-label="清除搜索">
              ×
            </button>
          )}
        </div>
        {apps.length > 0 && (
          <select
            className="app-filter"
            aria-label="按应用筛选"
            value={appFilter}
            onChange={e => setAppFilter(e.target.value)}
          >
            <option value="all">全部应用</option>
            {apps.map(app => (
              <option key={app} value={app}>
                {app}
              </option>
            ))}
          </select>
        )}
        {items.length > 0 && (
          <button
            type="button"
            className={confirmClear ? 'danger' : 'ghost-btn'}
            onClick={() => void clearAll()}
          >
            {confirmClear ? '确认清空' : '清空历史'}
          </button>
        )}
      </div>

      {notice && <p className="inline-status error">{notice}</p>}

      {grouped.length === 0 ? (
        <div className="empty-state">
          <div className="empty-icon" aria-hidden="true">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6">
              <path d="M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3Z" />
              <path d="M19 11a7 7 0 0 1-14 0m7 7v3" />
            </svg>
          </div>
          <h3>{items.length === 0 ? '还没有听写记录' : '没有匹配的记录'}</h3>
          <p>
            {items.length === 0
              ? `把光标放入任意输入框，按下 ${hotkeyLabel} 说话（当前风格：${activeStyleName}），文字会自动上屏并记录在这里。`
              : '试试换个关键词或切换应用筛选。'}
          </p>
        </div>
      ) : (
        <div className="history-groups">
          {grouped.map(group => (
            <section className="history-day" key={group.label}>
              <h2 className="day-title">{group.label}</h2>
              <div className="history-list">
                {group.list.map((item, idx) => {
                  const key = item.id || `${item.at}-${idx}`
                  const sourceTitle = formatSourceTitle(item.app_name, item.window_title)
                  const showRaw = expandedKey === key
                  const hasDiff = item.raw.trim() && item.raw.trim() !== item.text.trim()
                  return (
                    <article className="history-card" key={key}>
                      <p className="history-text">{item.text}</p>
                      {showRaw && hasDiff && (
                        <div className="history-raw">
                          <span>识别原文：</span>
                          {item.raw}
                        </div>
                      )}
                      <div className="history-foot">
                        <div className="history-meta">
                          <span className="meta-time">{formatClock(item.at)}</span>
                          <span className="meta-style">{styleLabel(item)}</span>
                          {item.app_name && (
                            <span className="meta-app" title={item.window_title || item.app_name}>
                              <strong>{item.app_name}</strong>
                              {sourceTitle && <em> · {sourceTitle}</em>}
                            </span>
                          )}
                          {item.elapsed_ms > 0 && (
                            <span className="meta-elapsed">{(item.elapsed_ms / 1000).toFixed(1)}s</span>
                          )}
                        </div>
                        <div className="history-actions">
                          <button
                            type="button"
                            className="card-icon-btn"
                            title="复制文本"
                            onClick={() => void copy(item, key)}
                          >
                            {copiedKey === key ? '已复制' : '复制'}
                          </button>
                          {hasDiff && (
                            <button
                              type="button"
                              className="card-icon-btn"
                              title="对比识别原文"
                              onClick={() => setExpandedKey(showRaw ? null : key)}
                            >
                              {showRaw ? '收起原文' : '原文'}
                            </button>
                          )}
                          <button
                            type="button"
                            className="card-icon-btn danger-text"
                            title="删除此条记录"
                            onClick={() => void removeOne(item)}
                          >
                            删除
                          </button>
                        </div>
                      </div>
                    </article>
                  )
                })}
              </div>
            </section>
          ))}
        </div>
      )}

      {items.length > 6 && (
        <button
          type="button"
          className="scroll-top-btn"
          title="回到顶部"
          aria-label="回到顶部"
          onClick={() => topRef.current?.scrollIntoView({ behavior: 'smooth', block: 'start' })}
        >
          ↑
        </button>
      )}
    </div>
  )
}
