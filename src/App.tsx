import { useEffect, useRef, useState } from 'react'
import { api, subscribe } from './api'
import type { Config, Style } from './types'
import HistoryPage from './pages/HistoryPage'
import ModelsPage from './pages/ModelsPage'
import StylesPage from './pages/StylesPage'
import StatsPage from './pages/StatsPage'
import SettingsPage, { formatKeyName, type SettingsSection } from './pages/SettingsPage'

type MainView = 'history' | 'styles' | 'models' | 'settings'

const SETTINGS_NAV: { id: SettingsSection; label: string; icon: string }[] = [
  { id: 'hotkey', label: '快捷键', icon: 'keyboard' },
  { id: 'audio', label: '麦克风', icon: 'mic' },
  { id: 'hotwords', label: '热词规则', icon: 'book' },
  { id: 'system', label: '系统', icon: 'gear' },
  { id: 'stats', label: '统计', icon: 'chart' },
]

function NavIcon({ name }: { name: string }) {
  const paths: Record<string, string> = {
    home: 'M3 10.5 12 3l9 7.5V20a1 1 0 0 1-1 1h-5.5v-6.5h-5V21H4a1 1 0 0 1-1-1v-9.5Z',
    styles: 'm12 3 8.5 5-8.5 5-8.5-5L12 3Zm-8.5 9 8.5 5 8.5-5m-17 4 8.5 5 8.5-5',
    models: 'M7 7h10v10H7V7Zm3-4v4m4-4v4m-4 10v4m4-4v4M3 10h4m-4 4h4m10-4h4m-4 4h4',
    gear: 'M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6Zm7.4-2a7.5 7.5 0 0 0 0-2l2-1.5-2-3.4-2.3.8a7.4 7.4 0 0 0-1.7-1L15 3.5h-4l-.4 2.4a7.4 7.4 0 0 0-1.7 1l-2.3-.8-2 3.4 2 1.5a7.5 7.5 0 0 0 0 2l-2 1.5 2 3.4 2.3-.8a7.4 7.4 0 0 0 1.7 1l.4 2.4h4l.4-2.4a7.4 7.4 0 0 0 1.7-1l2.3.8 2-3.4-2-1.5Z',
    keyboard: 'M3 7a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7Zm4 3h.01M11 10h.01M15 10h.01M7 14h10',
    mic: 'M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3Zm7 8a7 7 0 0 1-14 0m7 7v3',
    book: 'M5 4h11a3 3 0 0 1 3 3v13H8a3 3 0 0 0-3 3V4Zm0 13a3 3 0 0 1 3-3h11',
    chart: 'M4 19h16M7 16v-5m5 5V7m5 9v-8',
    back: 'M15 18l-6-6 6-6',
  }
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.75"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d={paths[name] ?? paths.gear} />
    </svg>
  )
}

function isValidOptionalUrl(raw: string, schemes: string[]): boolean {
  const trimmed = raw.trim()
  if (!trimmed) return true
  try {
    const parsed = new URL(trimmed)
    const proto = parsed.protocol.replace(/:$/, '')
    return schemes.includes(proto) && Boolean(parsed.hostname) && !parsed.hash
  } catch {
    return false
  }
}

function sanitizeOptionalUrl(
  next: string,
  fallback: string | undefined,
  schemes: string[],
  onSkipped: () => void,
): string {
  if (isValidOptionalUrl(next, schemes)) return next
  onSkipped()
  if (fallback && isValidOptionalUrl(fallback, schemes)) return fallback
  return ''
}

function sanitizeProxy(
  next: Config['asr']['proxy'],
  fallback: Config['asr']['proxy'] | undefined,
  onSkipped: () => void,
): Config['asr']['proxy'] {
  if (next.mode !== 'custom') return next
  const proxySchemes = ['http', 'https', 'socks5', 'socks5h']
  if (isValidOptionalUrl(next.url, proxySchemes)) return next
  onSkipped()
  const safeUrl =
    fallback?.url && isValidOptionalUrl(fallback.url, proxySchemes) ? fallback.url : ''
  return { ...next, url: safeUrl }
}

/**
 * 仅对尚未输完的 URL / 自定义代理字段回退到上次已保存的合法值，
 * 确保其他设置（热键、风格、开关、主题等）永远可以正常自动落盘。
 */
function sanitizeConfigForSave(
  target: Config,
  lastSaved: Config | null,
): { payload: Config; hasPartialUrl: boolean } {
  const http = ['http', 'https']
  const ws = ['ws', 'wss']
  let hasPartialUrl = false
  const markSkipped = () => {
    hasPartialUrl = true
  }

  const nextProfiles: Config['llm']['profiles'] = {}
  for (const [id, profile] of Object.entries(target.llm.profiles ?? {})) {
    const prev = lastSaved?.llm.profiles?.[id]
    nextProfiles[id] = {
      ...profile,
      base_url: sanitizeOptionalUrl(profile.base_url, prev?.base_url, http, markSkipped),
      proxy: sanitizeProxy(profile.proxy, prev?.proxy, markSkipped),
    }
  }

  const payload: Config = {
    ...target,
    asr: {
      ...target.asr,
      url: sanitizeOptionalUrl(target.asr.url, lastSaved?.asr.url, ws, markSkipped),
      proxy: sanitizeProxy(target.asr.proxy, lastSaved?.asr.proxy, markSkipped),
    },
    llm: {
      ...target.llm,
      base_url: sanitizeOptionalUrl(target.llm.base_url, lastSaved?.llm.base_url, http, markSkipped),
      proxy: sanitizeProxy(target.llm.proxy, lastSaved?.llm.proxy, markSkipped),
      profiles: nextProfiles,
    },
    registry: {
      ...target.registry,
      url: sanitizeOptionalUrl(target.registry.url, lastSaved?.registry.url, http, markSkipped),
      proxy: sanitizeProxy(target.registry.proxy, lastSaved?.registry.proxy, markSkipped),
    },
  }
  return { payload, hasPartialUrl }
}

export default function App() {
  const [view, setView] = useState<MainView>('history')
  const [settingsSection, setSettingsSection] = useState<SettingsSection>('hotkey')
  const [config, setConfig] = useState<Config>()
  const [styles, setStyles] = useState<Style[]>([])
  const [saveState, setSaveState] = useState<{ kind: 'idle' | 'saving' | 'saved' | 'error'; text: string }>({
    kind: 'idle',
    text: '',
  })

  // 串行防抖自动保存队列，保证多次快速改动按最终状态可靠落盘
  const latestConfigRef = useRef<Config | null>(null)
  const lastSavedConfigRef = useRef<Config | null>(null)
  const timerRef = useRef<number | null>(null)
  const fadeRef = useRef<number | null>(null)
  const writingRef = useRef(false)
  const queuedRef = useRef(false)

  async function flushSave() {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current)
      timerRef.current = null
    }
    if (writingRef.current) {
      queuedRef.current = true
      return
    }
    const target = latestConfigRef.current
    if (!target) return
    const { payload, hasPartialUrl } = sanitizeConfigForSave(target, lastSavedConfigRef.current)
    writingRef.current = true
    setSaveState({ kind: 'saving', text: '保存中…' })
    try {
      await api.saveConfig(payload)
      lastSavedConfigRef.current = payload
      if (hasPartialUrl) {
        if (fadeRef.current !== null) window.clearTimeout(fadeRef.current)
        setSaveState({ kind: 'saving', text: '已保存其他设置（有地址待补全）' })
      } else {
        setSaveState({ kind: 'saved', text: '已自动保存' })
        if (fadeRef.current !== null) window.clearTimeout(fadeRef.current)
        fadeRef.current = window.setTimeout(() => {
          setSaveState(prev => (prev.kind === 'saved' ? { kind: 'idle', text: '' } : prev))
        }, 1600)
      }
    } catch (error) {
      setSaveState({ kind: 'error', text: String(error) })
    } finally {
      writingRef.current = false
      if (queuedRef.current) {
        queuedRef.current = false
        void flushSave()
      }
    }
  }

  function scheduleSave(next: Config, immediate = false) {
    latestConfigRef.current = next
    setConfig(next)
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current)
      timerRef.current = null
    }
    if (immediate) {
      void flushSave()
    } else {
      setSaveState({ kind: 'saving', text: '正在保存…' })
      timerRef.current = window.setTimeout(() => {
        void flushSave()
      }, 420)
    }
  }

  function patchConfig(update: Partial<Config>, immediate = false) {
    const base = latestConfigRef.current ?? config
    if (!base) return
    scheduleSave({ ...base, ...update }, immediate)
  }

  // 应用主题到根节点
  useEffect(() => {
    const mode = config?.general.theme ?? 'system'
    const root = document.documentElement
    if (mode === 'light' || mode === 'dark') {
      root.dataset.theme = mode
    } else {
      delete root.dataset.theme
    }
  }, [config?.general.theme])

  useEffect(() => {
    void Promise.all([api.config(), api.styles()])
      .then(([value, list]) => {
        latestConfigRef.current = value
        lastSavedConfigRef.current = value
        setConfig(value)
        setStyles(list)
      })
      .catch(error => setSaveState({ kind: 'error', text: String(error) }))

    const onHideOrUnload = () => {
      if (timerRef.current !== null) {
        void flushSave()
      }
    }
    window.addEventListener('beforeunload', onHideOrUnload)
    document.addEventListener('visibilitychange', onHideOrUnload)

    const unsub = subscribe('style-changed', id => {
      setConfig(prev => {
        if (!prev) return prev
        const next = { ...prev, active_style: id }
        latestConfigRef.current = next
        if (lastSavedConfigRef.current) {
          lastSavedConfigRef.current = { ...lastSavedConfigRef.current, active_style: id }
        }
        return next
      })
    })
    return () => {
      unsub()
      window.removeEventListener('beforeunload', onHideOrUnload)
      document.removeEventListener('visibilitychange', onHideOrUnload)
      if (timerRef.current !== null) window.clearTimeout(timerRef.current)
      if (fadeRef.current !== null) window.clearTimeout(fadeRef.current)
    }
  }, [])

  const activeStyleName = styles.find(s => s.id === config?.active_style)?.name ?? '中度整理'
  const hotkeyLabel = config?.general.hotkey?.map(formatKeyName).join(' + ') || 'RAlt'

  const headerMeta: Record<MainView, { title: string; desc: string }> = {
    history: {
      title: '历史记录',
      desc: `当前风格：${activeStyleName} · 按 ${hotkeyLabel} 开始语音输入`,
    },
    styles: {
      title: '整理风格',
      desc: '点击切换风格或直接编辑 Prompt，所有更改自动保存。',
    },
    models: {
      title: '模型服务',
      desc: '管理默认语音识别与文本整理模型，支持自动获取模型与连通性测试。',
    },
    settings: {
      title: SETTINGS_NAV.find(s => s.id === settingsSection)?.label ?? '系统设置',
      desc:
        settingsSection === 'stats'
          ? '本机语音输入活跃度、效率估算与常用应用分布。'
          : '所有选项修改后自动生效并保存。',
    },
  }

  return (
    <div className={view === 'settings' ? 'shell settings-shell' : 'shell compact-shell'}>
      {view === 'settings' ? (
        <aside className="settings-rail">
          <button
            type="button"
            className="back-btn"
            onClick={() => setView('history')}
          >
            <NavIcon name="back" />
            <span>返回应用</span>
          </button>
          <nav className="settings-nav" aria-label="系统设置分类">
            {SETTINGS_NAV.map(item => (
              <button
                key={item.id}
                type="button"
                aria-current={settingsSection === item.id ? 'page' : undefined}
                onClick={() => setSettingsSection(item.id)}
              >
                <NavIcon name={item.icon} />
                <span>{item.label}</span>
              </button>
            ))}
          </nav>
          <div className="rail-meta">PureVoice v0.1.0 · MIT</div>
        </aside>
      ) : (
        <aside className="icon-rail" aria-label="主导航">
          <div className="rail-top">
            <button
              type="button"
              className="icon-nav-btn"
              title="历史记录"
              aria-label="历史记录"
              aria-current={view === 'history' ? 'page' : undefined}
              onClick={() => setView('history')}
            >
              <NavIcon name="home" />
            </button>
            <button
              type="button"
              className="icon-nav-btn"
              title="整理风格"
              aria-label="整理风格"
              aria-current={view === 'styles' ? 'page' : undefined}
              onClick={() => setView('styles')}
            >
              <NavIcon name="styles" />
            </button>
            <button
              type="button"
              className="icon-nav-btn"
              title="模型服务"
              aria-label="模型服务"
              aria-current={view === 'models' ? 'page' : undefined}
              onClick={() => setView('models')}
            >
              <NavIcon name="models" />
            </button>
          </div>
          <div className="rail-bottom">
            <button
              type="button"
              className="icon-nav-btn"
              title="系统设置"
              aria-label="系统设置"
              onClick={() => setView('settings')}
            >
              <NavIcon name="gear" />
            </button>
          </div>
        </aside>
      )}

      <main className="main-pane">
        <header className="top-bar">
          <div className="top-title">
            <h1>{headerMeta[view].title}</h1>
            <p>{headerMeta[view].desc}</p>
          </div>
          {saveState.kind !== 'idle' && (
            <output
              className={
                saveState.kind === 'error'
                  ? 'autosave-pill err'
                  : saveState.kind === 'saving'
                    ? 'autosave-pill busy'
                    : 'autosave-pill ok'
              }
            >
              {saveState.text}
            </output>
          )}
        </header>

        <div className="content-wrap">
          {!config ? (
            <p role="status" className="muted">
              正在加载配置…
            </p>
          ) : view === 'history' ? (
            <HistoryPage
              styles={styles}
              activeStyleName={activeStyleName}
              hotkeyLabel={hotkeyLabel}
            />
          ) : view === 'styles' ? (
            <StylesPage
              config={config}
              styles={styles}
              refresh={async () => setStyles(await api.styles())}
              activate={active_style => patchConfig({ active_style }, true)}
              onRegistryChange={(registry, immediate) => patchConfig({ registry }, immediate)}
            />
          ) : view === 'models' ? (
            <ModelsPage
              config={config}
              onAsrChange={(asr, immediate) => patchConfig({ asr }, immediate)}
              onLlmChange={(llm, immediate) => patchConfig({ llm }, immediate)}
            />
          ) : settingsSection === 'stats' ? (
            <StatsPage />
          ) : (
            <SettingsPage
              section={settingsSection}
              config={config}
              onGeneralChange={(general, immediate) => patchConfig({ general }, immediate)}
              onAsrChange={(asr, immediate) => patchConfig({ asr }, immediate)}
              onRemovePeriodChange={remove_trailing_period =>
                patchConfig({ remove_trailing_period }, true)
              }
            />
          )}
        </div>
      </main>
    </div>
  )
}
