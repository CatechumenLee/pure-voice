import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type {
  Asr,
  AsrModelCatalog,
  Config,
  History,
  Llm,
  OverlayState,
  PackDetail,
  PackSummary,
  ProbeResult,
  Registry,
  Stats,
  Style,
} from './types'
import none from '../styles/none.md?raw'
import light from '../styles/light.md?raw'
import medium from '../styles/medium.md?raw'
import deep from '../styles/deep.md?raw'

const builtin = [
  { id: 'none', name: '不整理', prompt: none, builtin: true },
  { id: 'light', name: '轻度整理', prompt: light, builtin: true },
  { id: 'medium', name: '中度整理', prompt: medium, builtin: true },
  { id: 'deep', name: '深度整理', prompt: deep, builtin: true },
]

const direct = { mode: 'direct' as const, url: '' }
let config: Config = {
  general: {
    hotkey: [0xa5],
    mode: 'hybrid',
    hold_threshold_ms: 320,
    middle_mouse: false,
    microphone: '',
    mute_system: false,
    restore_clipboard: true,
    sound: true,
    autostart: false,
    silent_start: false,
    theme: 'system',
  },
  asr: {
    provider: 'aliyun',
    url: 'wss://dashscope.aliyuncs.com/api-ws/v1/inference',
    model: 'qwen-audio-3.1-asr-flash-streaming',
    language: 'zh',
    workspace_id: '',
    api_key: '',
    proxy: direct,
  },
  llm: {
    enabled: true,
    provider: 'aliyun',
    base_url: 'https://dashscope.aliyuncs.com/compatible-mode/v1',
    model: 'qwen3.8-flash',
    api_key: '',
    short_text_skip_chars: 6,
    fallback_to_raw_on_error: true,
    temperature: 0.1,
    timeout_secs: 15,
    proxy: direct,
    profiles: {
      aliyun: {
        base_url: 'https://dashscope.aliyuncs.com/compatible-mode/v1',
        model: 'qwen3.8-flash',
        api_key: '',
        proxy: direct,
      },
      deepseek: {
        base_url: 'https://api.deepseek.com/v1',
        model: 'deepseek-chat',
        api_key: '',
        proxy: direct,
      },
      custom: {
        base_url: '',
        model: '',
        api_key: '',
        proxy: direct,
      },
    },
  },
  registry: { url: 'https://apic.openless.top', proxy: direct },
  active_style: 'medium',
  remove_trailing_period: false,
}
let styles = structuredClone(builtin)
let hotwords = ''
let mockHistory: History[] = [
  {
    id: 'preview-1',
    at: Math.floor(Date.now() / 1000) - 180,
    raw: '嗯那个帮我把历史记录做成闪电说这种风格，还能看到是在哪个软件和哪个文件里输入的',
    text: '帮我把历史记录做成闪电说这种风格，还能看到是在哪个软件和哪个文件里输入的。',
    style: 'medium',
    style_name: '中度整理',
    app_name: 'VS Code',
    window_title: 'App.tsx - yuyin - Visual Studio Code',
    recording_ms: 8200,
    elapsed_ms: 1120,
  },
  {
    id: 'preview-2',
    at: Math.floor(Date.now() / 1000) - 920,
    raw: '今天下午三点同步一下语音输入法的界面和自动保存功能',
    text: '今天下午三点同步一下语音输入法的界面和自动保存功能。',
    style: 'medium',
    style_name: '中度整理',
    app_name: 'Kettu',
    window_title: 'PureVoice 讨论 - Kettu',
    recording_ms: 6100,
    elapsed_ms: 890,
  },
]

export const desktop = isTauri()
const preview = '浏览器仅用于预览界面。请在 PureVoice 桌面应用中使用在线服务。'

function call<T>(command: string, args: Record<string, unknown> = {}, fallback?: () => T): Promise<T> {
  if (desktop) return invoke<T>(command, args)
  return fallback ? Promise.resolve().then(fallback) : Promise.reject(preview)
}

function updateStyle(style: Style) {
  styles = [...styles.filter(s => s.id !== style.id), style]
  return style
}

export const api = {
  config: () => call<Config>('get_config', {}, () => structuredClone(config)),
  saveConfig: (value: Config) =>
    call<void>('save_config', { config: value }, () => {
      config = structuredClone(value)
    }),
  microphones: () => call<string[]>('microphones', {}, () => ['系统默认麦克风（预览）']),
  record: (enabled: boolean) => call<void>('record_hotkey', { enabled }, () => {}),
  testAsr: (value: Asr) => call<ProbeResult>('test_asr', { config: value }),
  fetchAsrModels: (value: Asr) => call<AsrModelCatalog>('fetch_asr_models', { config: value }),
  testLlm: (value: Llm) => call<ProbeResult>('test_llm', { config: value }),
  fetchLlmModels: (value: Llm) => call<string[]>('fetch_llm_models', { config: value }),
  tryStyle: (value: Config, id: string, prompt: string, text: string) =>
    call<string>('try_style', { config: value, id, prompt, text }),
  styles: () => call<Style[]>('list_styles', {}, () => [...styles]),
  saveStyle: (id: string | null, name: string, prompt: string) =>
    call<Style>('save_style', { id, name, prompt }, () =>
      updateStyle({
        id: id ?? crypto.randomUUID(),
        name,
        prompt,
        builtin: builtin.some(s => s.id === id),
      }),
    ),
  copyStyle: (id: string) =>
    call<Style>('copy_style', { id }, () => {
      const source = styles.find(s => s.id === id)!
      return updateStyle({
        ...source,
        id: crypto.randomUUID(),
        name: source.name + ' 副本',
        builtin: false,
      })
    }),
  deleteStyle: (id: string) =>
    call<string>('delete_style', { id }, () => {
      styles = styles.filter(s => s.id !== id)
      if (config.active_style === id) config.active_style = styles[0]?.id ?? 'none'
      return config.active_style
    }),
  resetStyle: (id: string) =>
    call<Style>('reset_style', { id }, () => updateStyle(builtin.find(s => s.id === id)!)),
  hotwords: () => call<string>('get_hotwords', {}, () => hotwords),
  saveHotwords: (text: string) =>
    call<void>('save_hotwords', { text }, () => {
      hotwords = text
    }),
  history: () => call<History[]>('get_history', {}, () => [...mockHistory]),
  clearHistory: () =>
    call<void>('clear_history', {}, () => {
      mockHistory = []
    }),
  deleteHistory: (id: string, at: number) =>
    call<void>('delete_history', { id, at }, () => {
      mockHistory = mockHistory.filter(h => (id ? h.id !== id : h.at !== at))
    }),
  stats: () =>
    call<Stats>('get_stats', {}, () => {
      const today = new Date()
      const fmt = (d: Date) =>
        `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
      const daily: Record<string, { count: number; chars: number; recording_ms: number }> = {}
      for (let i = 0; i < 18; i++) {
        const d = new Date(today)
        d.setDate(today.getDate() - i)
        if (i % 4 !== 2) {
          daily[fmt(d)] = { count: 4 + (i % 7) * 3, chars: 320 + (i % 5) * 180, recording_ms: 95_000 }
        }
      }
      return {
        total_sessions: 142,
        total_chars: 12480,
        total_recording_ms: 3_780_000,
        daily,
        apps: { 'VS Code': 58, Kettu: 41, 微信: 26, Chrome: 17 },
        styles: { 中度整理: 96, 轻度整理: 31, 深度整理: 15 },
      }
    }),
  listRegistryPacks: (registry: Registry, query: string, sort: string, limit = 24) =>
    call<PackSummary[]>('list_registry_packs', { config: registry, query, sort, limit }),
  getRegistryPackDetail: (registry: Registry, packId: string) =>
    call<PackDetail>('get_registry_pack_detail', { config: registry, packId }),
  importRegistryPack: (registry: Registry, packId: string) =>
    call<Style>('import_registry_pack', { config: registry, packId }),
}

interface Events {
  'hotkey-recorded': number[]
  'style-changed': string
  'history-changed': null
  'overlay-state': OverlayState
  'overlay-rms': number
}
export function subscribe<Event extends keyof Events>(
  event: Event,
  callback: (value: Events[Event]) => void,
) {
  if (!desktop) return () => {}
  const result = listen<Events[Event]>(event, signal => callback(signal.payload))
  return () => {
    void result.then(unlisten => unlisten()).catch(() => {})
  }
}
