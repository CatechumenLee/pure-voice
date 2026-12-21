export type ProxyMode = 'direct' | 'system' | 'custom'
export type ThemeMode = 'light' | 'dark' | 'system'
export interface Proxy { mode: ProxyMode; url: string }
export interface General {
  hotkey: number[]
  mode: 'hybrid' | 'toggle' | 'push_to_talk'
  hold_threshold_ms: number
  middle_mouse: boolean
  microphone: string
  mute_system: boolean
  sound: boolean
  restore_clipboard: boolean
  autostart: boolean
  silent_start: boolean
  theme: ThemeMode
}
export interface Asr {
  provider: string
  url: string
  model: string
  api_key: string
  workspace_id: string
  language: string
  proxy: Proxy
}
export interface LlmProfile {
  base_url: string
  model: string
  api_key: string
  proxy: Proxy
}
export interface Llm {
  enabled: boolean
  provider: string
  base_url: string
  model: string
  api_key: string
  short_text_skip_chars: number
  fallback_to_raw_on_error: boolean
  temperature: number
  timeout_secs: number
  proxy: Proxy
  profiles: Record<string, LlmProfile>
}
export interface Registry {
  url: string
  proxy: Proxy
}
export interface ProbeResult {
  latency_ms: number
  summary: string
  detail: string
}
export interface AsrModelCatalog {
  models: string[]
  remote_count: number
  note: string
}
export interface PackSummary {
  id: string
  name: string
  description: string
  authorLogin: string
  version: string
  baseMode: string
  tags: string[]
  likeCount: number
  downloadCount: number
}
export interface PackDetail {
  id: string
  name: string
  description: string
  authorLogin: string
  version: string
  tags: string[]
  prompt: string
}
export interface Config {
  config_version?: number
  general: General
  asr: Asr
  llm: Llm
  registry: Registry
  active_style: string
  remove_trailing_period: boolean
}
export interface Style { id: string; name: string; prompt: string; builtin: boolean }
export interface History {
  id: string
  at: number
  raw: string
  text: string
  style: string
  style_name: string
  app_name: string
  window_title: string
  recording_ms: number
  elapsed_ms: number
}
export interface DailyStats {
  count: number
  chars: number
  recording_ms: number
}
export interface Stats {
  total_sessions: number
  total_chars: number
  total_recording_ms: number
  daily: Record<string, DailyStats>
  apps: Record<string, number>
  styles: Record<string, number>
}
export interface OverlayState {
  phase: 'idle' | 'recording' | 'recognizing' | 'organizing' | 'injecting' | 'notice' | 'error'
  message: string
  preview: string
}
