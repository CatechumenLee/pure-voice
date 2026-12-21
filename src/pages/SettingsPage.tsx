import { useEffect, useRef, useState, type KeyboardEvent } from 'react'
import { api, desktop, subscribe } from '../api'
import { Segmented, Switch } from '../fields'
import type { Asr, Config, General, ThemeMode } from '../types'

export type SettingsSection = 'hotkey' | 'audio' | 'hotwords' | 'system' | 'stats'

const KEY_NAMES: Record<number, string> = {
  8: 'Backspace', 9: 'Tab', 13: 'Enter', 16: 'Shift', 17: 'Ctrl', 18: 'Alt', 32: 'Space',
  33: 'Page Up', 34: 'Page Down', 35: 'End', 36: 'Home', 37: '←', 38: '↑', 39: '→', 40: '↓',
  45: 'Insert', 46: 'Delete', 91: 'LWin', 92: 'RWin', 160: 'LShift', 161: 'RShift',
  162: 'LCtrl', 163: 'RCtrl', 164: 'LAlt', 165: 'RAlt',
}

export function formatKeyName(key: number): string {
  if (KEY_NAMES[key]) return KEY_NAMES[key]
  if ((key >= 48 && key <= 57) || (key >= 65 && key <= 90)) return String.fromCharCode(key)
  if (key >= 112 && key <= 135) return 'F' + (key - 111)
  return 'VK 0x' + key.toString(16).toUpperCase()
}

const HOTKEY_PRESETS: { label: string; keys: number[] }[] = [
  { label: '右 Alt', keys: [165] },
  { label: '右 Ctrl', keys: [163] },
  { label: 'Alt + Space', keys: [18, 32] },
  { label: 'F9', keys: [120] },
]

const TRIGGER_MODES: { value: General['mode']; title: string; desc: string }[] = [
  { value: 'hybrid', title: '混合模式', desc: '轻按开关录音，长按则松手即停' },
  { value: 'toggle', title: '短按切换', desc: '按一下开始，再按一下结束' },
  { value: 'push_to_talk', title: '按住说话', desc: '按住录音，松手立即结束' },
]

const LANGUAGES = [
  { code: 'zh', label: '简体中文' },
  { code: 'en', label: '英语' },
  { code: 'ja', label: '日语' },
  { code: 'ko', label: '韩语' },
  { code: 'yue', label: '粤语' },
]

export default function SettingsPage({
  section,
  config,
  onGeneralChange,
  onAsrChange,
  onRemovePeriodChange,
}: {
  section: SettingsSection
  config: Config
  onGeneralChange: (general: General, immediate?: boolean) => void
  onAsrChange: (asr: Asr, immediate?: boolean) => void
  onRemovePeriodChange: (remove: boolean) => void
}) {
  const [microphones, setMicrophones] = useState<string[]>([])
  const [recording, setRecording] = useState(false)
  const [notice, setNotice] = useState('')
  const [hotwords, setHotwords] = useState('')
  const [hotwordStatus, setHotwordStatus] = useState('')
  const hotwordLoadedRef = useRef(false)
  const hotwordTimerRef = useRef<number | null>(null)
  const latestRef = useRef({ general: config.general, onGeneralChange })
  latestRef.current = { general: config.general, onGeneralChange }

  const patchGeneral = (update: Partial<General>, immediate = true) =>
    onGeneralChange({ ...config.general, ...update }, immediate)

  function loadMicrophones() {
    void api
      .microphones()
      .then(list => {
        setMicrophones(list)
        setNotice('')
      })
      .catch(error => setNotice(String(error)))
  }

  useEffect(() => {
    loadMicrophones()
    void api
      .hotwords()
      .then(text => {
        setHotwords(text)
        hotwordLoadedRef.current = true
      })
      .catch(error => setHotwordStatus(String(error)))
    return () => {
      void api.record(false).catch(() => {})
      if (hotwordTimerRef.current !== null) window.clearTimeout(hotwordTimerRef.current)
    }
  }, [])

  useEffect(
    () =>
      subscribe('hotkey-recorded', keys => {
        setRecording(false)
        if (keys.length) {
          latestRef.current.onGeneralChange(
            { ...latestRef.current.general, hotkey: keys },
            true,
          )
        }
      }),
    [],
  )

  function handleHotwordsChange(next: string) {
    setHotwords(next)
    if (!hotwordLoadedRef.current) return
    setHotwordStatus('保存中…')
    if (hotwordTimerRef.current !== null) window.clearTimeout(hotwordTimerRef.current)
    hotwordTimerRef.current = window.setTimeout(() => {
      void api
        .saveHotwords(next)
        .then(() => setHotwordStatus('已自动保存'))
        .catch(error => setHotwordStatus(String(error)))
    }, 500)
  }

  async function toggleRecording() {
    try {
      await api.record(!recording)
      setRecording(!recording)
    } catch (error) {
      setNotice(String(error))
    }
  }

  function previewKey(event: KeyboardEvent) {
    if (desktop || !recording) return
    event.preventDefault()
    if (event.key !== 'Escape') {
      const side = event.location === 2 ? 1 : 0
      const key =
        ({ Alt: 164 + side, Control: 162 + side, Shift: 160 + side, Meta: 91 + side })[event.key] ??
        event.keyCode
      const keys = [
        ...(event.ctrlKey && event.key !== 'Control' ? [17] : []),
        ...(event.altKey && event.key !== 'Alt' ? [18] : []),
        ...(event.shiftKey && event.key !== 'Shift' ? [16] : []),
        key,
      ]
      if (key >= 8 && key <= 254) patchGeneral({ hotkey: keys }, true)
    }
    setRecording(false)
  }

  const keysEqual = (a: number[], b: number[]) => a.length === b.length && a.every((v, i) => v === b[i])

  const activeLangs = config.asr.language
    .split(',')
    .map(s => s.trim())
    .filter(Boolean)

  function toggleLang(code: string) {
    const next = activeLangs.includes(code)
      ? activeLangs.filter(item => item !== code)
      : [...activeLangs, code]
    onAsrChange({ ...config.asr, language: next.join(',') }, true)
  }

  if (section === 'hotkey') {
    return (
      <div className="settings-stack" onKeyDown={previewKey}>
        <section className="settings-block">
          <h3>触发快捷键</h3>
          <div className="setting-card">
            <div className="hotkey-box">
              <div className="keys" aria-label="当前热键">
                {config.general.hotkey.map((key, index) => (
                  <kbd key={index}>{formatKeyName(key)}</kbd>
                ))}
              </div>
              <button
                type="button"
                className={recording ? 'primary' : 'secondary-btn'}
                onClick={() => void toggleRecording()}
              >
                {recording ? '请按下快捷键…（Esc 取消）' : '录制快捷键'}
              </button>
            </div>

            <div className="chip-row">
              <span className="chip-label">快捷预设：</span>
              {HOTKEY_PRESETS.map(preset => (
                <button
                  key={preset.label}
                  type="button"
                  className={keysEqual(config.general.hotkey, preset.keys) ? 'chip active' : 'chip'}
                  onClick={() => patchGeneral({ hotkey: preset.keys }, true)}
                >
                  {preset.label}
                </button>
              ))}
            </div>
          </div>
        </section>

        <section className="settings-block">
          <h3>触发方式</h3>
          <div className="setting-card">
            <div className="choice-grid three">
              {TRIGGER_MODES.map(mode => (
                <button
                  key={mode.value}
                  type="button"
                  className={config.general.mode === mode.value ? 'choice-card active' : 'choice-card'}
                  onClick={() => patchGeneral({ mode: mode.value }, true)}
                >
                  <strong>{mode.title}</strong>
                  <span>{mode.desc}</span>
                </button>
              ))}
            </div>

            {config.general.mode === 'hybrid' && (
              <div className="setting-row stack-mobile">
                <div>
                  <strong>长按判定阈值（{config.general.hold_threshold_ms} ms）</strong>
                  <p>按住超过此时长则视为按住说话，松开立刻结束录音</p>
                </div>
                <input
                  type="range"
                  className="slider compact-slider"
                  min={150}
                  max={800}
                  step={10}
                  value={config.general.hold_threshold_ms}
                  onChange={e => patchGeneral({ hold_threshold_ms: Number(e.target.value) }, true)}
                />
              </div>
            )}

            <div className="setting-row">
              <Switch
                label="启用鼠标中键触发"
                hint="沿用上方的触发方式，录音中随时按 Esc 取消"
                checked={config.general.middle_mouse}
                onChange={middle_mouse => patchGeneral({ middle_mouse }, true)}
              />
            </div>
          </div>
        </section>
        {notice && <p className="inline-status error">{notice}</p>}
      </div>
    )
  }

  if (section === 'audio') {
    return (
      <div className="settings-stack">
        <section className="settings-block">
          <h3>录音设备</h3>
          <div className="setting-card">
            <div className="setting-row stack-mobile">
              <div>
                <strong>输入麦克风</strong>
                <p>默认跟随系统，也可固定指定外接麦克风</p>
              </div>
              <div className="inline-controls">
                <select
                  className="compact-select"
                  value={config.general.microphone}
                  onChange={e => patchGeneral({ microphone: e.target.value }, true)}
                >
                  <option value="">跟随系统默认</option>
                  {config.general.microphone && !microphones.includes(config.general.microphone) && (
                    <option value={config.general.microphone}>{config.general.microphone}（不可用）</option>
                  )}
                  {microphones.map(name => (
                    <option key={name} value={name}>
                      {name}
                    </option>
                  ))}
                </select>
                <button type="button" className="ghost-btn" onClick={loadMicrophones}>
                  刷新
                </button>
              </div>
            </div>
          </div>
        </section>

        <section className="settings-block">
          <h3>音频体验</h3>
          <div className="setting-card">
            <div className="setting-row">
              <Switch
                label="录音时自动静音系统播放"
                hint="防止外放声音串入麦克风，录音结束后自动恢复原状态"
                checked={config.general.mute_system}
                onChange={mute_system => patchGeneral({ mute_system }, true)}
              />
            </div>
            <div className="setting-row">
              <Switch
                label="录音起止提示音"
                hint="轻柔短促的提示音，确认开始与结束时机"
                checked={config.general.sound}
                onChange={sound => patchGeneral({ sound }, true)}
              />
            </div>
          </div>
        </section>
      </div>
    )
  }

  if (section === 'hotwords') {
    return (
      <div className="settings-stack">
        <section className="settings-block">
          <h3>个人热词与纠错规则</h3>
          <div className="setting-card">
            <p className="card-note">
              每行一条规则（如 <code>百练 =&gt; 百炼</code> 或正则 <code>re:/([0-9]+) 号/ =&gt; $1号</code>），以{' '}
              <code>#</code> 开头为注释。编辑后自动保存，且会自动填充到风格 Prompt 中的{' '}
              <code>{'{{HOTWORDS}}'}</code>。
            </p>
            <textarea
              rows={9}
              className="mono"
              value={hotwords}
              placeholder={'# 示例\n百练 => 百炼\nre:/([0-9]+) 号/ => $1号'}
              onChange={e => handleHotwordsChange(e.target.value)}
            />
            {hotwordStatus && (
              <output
                className={
                  hotwordStatus.includes('无效') || hotwordStatus.includes('失败')
                    ? 'inline-status error'
                    : 'inline-status ok'
                }
              >
                {hotwordStatus}
              </output>
            )}
          </div>
        </section>

        <section className="settings-block">
          <h3>标点习惯</h3>
          <div className="setting-card">
            <div className="setting-row">
              <Switch
                label="移除句尾中文句号"
                hint="聊天软件输入更自然，仅去掉末尾多余的“。”，保留问号和感叹号"
                checked={config.remove_trailing_period}
                onChange={onRemovePeriodChange}
              />
            </div>
          </div>
        </section>
      </div>
    )
  }

  return (
    <div className="settings-stack">
      <section className="settings-block">
        <h3>语言</h3>
        <div className="setting-card">
          <div className="setting-row stack-mobile">
            <div>
              <strong>识别语言</strong>
              <p>可多选提升准确率；全部取消则交由模型自动检测</p>
            </div>
            <div className="chip-row">
              {LANGUAGES.map(lang => (
                <button
                  key={lang.code}
                  type="button"
                  className={activeLangs.includes(lang.code) ? 'chip active' : 'chip'}
                  onClick={() => toggleLang(lang.code)}
                >
                  {lang.label}
                </button>
              ))}
            </div>
          </div>
        </div>
      </section>

      <section className="settings-block">
        <h3>外观</h3>
        <div className="setting-card">
          <div className="setting-row stack-mobile">
            <div>
              <strong>主题</strong>
              <p>使用浅色、深色，或跟随系统设置</p>
            </div>
            <Segmented<ThemeMode>
              ariaLabel="主题"
              value={config.general.theme || 'system'}
              options={[
                { value: 'light', label: '浅色' },
                { value: 'dark', label: '深色' },
                { value: 'system', label: '系统' },
              ]}
              onChange={theme => patchGeneral({ theme }, true)}
            />
          </div>
        </div>
      </section>

      <section className="settings-block">
        <h3>启动与上屏</h3>
        <div className="setting-card">
          <div className="setting-row">
            <Switch
              label="开机自动启动"
              hint="启用后，PureVoice 将随 Windows 登录自动运行"
              checked={config.general.autostart}
              onChange={autostart => patchGeneral({ autostart }, true)}
            />
          </div>
          <div className="setting-row">
            <Switch
              label="静默启动"
              hint="启动时不弹出主窗口，可随时从系统托盘打开；关闭则启动即展示历史记录"
              checked={config.general.silent_start}
              onChange={silent_start => patchGeneral({ silent_start }, true)}
            />
          </div>
          <div className="setting-row">
            <Switch
              label="上屏后无痕还原剪贴板"
              hint="自动屏蔽 Win+V 剪贴板历史，并恢复你原本复制的文字或图片"
              checked={config.general.restore_clipboard}
              onChange={restore_clipboard => patchGeneral({ restore_clipboard }, true)}
            />
          </div>
        </div>
      </section>
    </div>
  )
}
