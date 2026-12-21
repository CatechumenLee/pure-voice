import { useEffect, useRef, useState } from 'react'
import { api } from '../api'
import { AsyncButton, Field, Group, ProxyFields, Segmented } from '../fields'
import type { Config, PackDetail, PackSummary, Registry, Style } from '../types'

const presets = [
  { id: 'none', name: '不整理', desc: '跳过大模型，仅本地热词规则后直出' },
  { id: 'light', name: '轻度整理', desc: '修正标点与错别字，保留口语原貌' },
  { id: 'medium', name: '中度整理', desc: '彻底去语气词和拖尾，保留信息与语气' },
  { id: 'deep', name: '深度整理', desc: '书面化润色与清晰结构排版' },
]
const empty = { id: '', name: '', prompt: '', builtin: false }
const OPENLESS_REGISTRY = 'https://apic.openless.top'

const SAMPLE_PRESETS = [
  '嗯，我们周三下午两点开会，不对，三点开会，大概就是讨论一下语音输入法啥的，可以吗？',
  '那个就比如说咱们能不能把阿里云百炼和 DeepSeek 都接进来呀，推荐一个呗？',
]

export default function StylesPage({
  config,
  styles,
  refresh,
  activate,
  onRegistryChange,
}: {
  config: Config
  styles: Style[]
  refresh: () => Promise<void>
  activate: (id: string) => void
  onRegistryChange: (registry: Registry, immediate?: boolean) => void
}) {
  const [edit, setEdit] = useState<Style>(
    () => styles.find(s => s.id === config.active_style) ?? styles[0] ?? empty,
  )
  const [sample, setSample] = useState(SAMPLE_PRESETS[0])
  const [notice, setNotice] = useState('')
  const [busy, setBusy] = useState(false)
  const [confirm, setConfirm] = useState(false)
  const [restoreId, setRestoreId] = useState('')
  const [query, setQuery] = useState('')
  const [sort, setSort] = useState<'popular' | 'latest'>('popular')
  const [packs, setPacks] = useState<PackSummary[]>([])
  const [registryBusy, setRegistryBusy] = useState(false)
  const [registryNotice, setRegistryNotice] = useState('')
  const [preview, setPreview] = useState<PackDetail | null>(null)
  const [importingId, setImportingId] = useState('')
  const saveTimerRef = useRef<number | null>(null)

  const deleted = presets.filter(preset => !styles.some(style => style.id === preset.id))
  const isBuiltinRegistry = config.registry.url.trim() === OPENLESS_REGISTRY

  // 初始加载或托盘切换风格后，确保当前编辑框同步
  useEffect(() => {
    if (!edit.id && styles.length > 0 && !edit.name && !edit.prompt) {
      const target = styles.find(s => s.id === config.active_style) ?? styles[0]
      if (target) setEdit(target)
    }
  }, [styles, config.active_style])

  useEffect(() => {
    return () => {
      if (saveTimerRef.current !== null) window.clearTimeout(saveTimerRef.current)
    }
  }, [])

  function select(style: Style) {
    if (saveTimerRef.current !== null) {
      window.clearTimeout(saveTimerRef.current)
      saveTimerRef.current = null
    }
    setEdit(style)
    setNotice('')
    setConfirm(false)
  }

  function editField(patch: Partial<Style>) {
    const next = { ...edit, ...patch }
    setEdit(next)
    // 已有风格编辑时 500ms 自动保存，无需再点保存按钮
    if (next.id && next.name.trim() && next.prompt.trim()) {
      setNotice('自动保存中…')
      if (saveTimerRef.current !== null) window.clearTimeout(saveTimerRef.current)
      const snapshot = { ...next }
      saveTimerRef.current = window.setTimeout(() => {
        void api
          .saveStyle(snapshot.id, snapshot.name, snapshot.prompt)
          .then(async () => {
            await refresh()
            setNotice('已自动保存')
          })
          .catch(error => setNotice(String(error)))
      }, 500)
    }
  }

  async function run(action: () => Promise<Style | void>, autoActivate = false) {
    setBusy(true)
    setNotice('')
    try {
      const result = await action()
      await refresh()
      if (result) {
        setEdit(result)
        if (autoActivate && result.id) activate(result.id)
      }
      setConfirm(false)
      setNotice('已更新并自动保存')
    } catch (error) {
      setNotice(String(error))
    } finally {
      setBusy(false)
    }
  }

  async function fetchPacks() {
    setRegistryBusy(true)
    setRegistryNotice('')
    setPreview(null)
    try {
      const list = await api.listRegistryPacks(config.registry, query, sort, 24)
      setPacks(list)
      setRegistryNotice(list.length ? `已加载 ${list.length} 个风格包` : '未找到匹配的风格包')
    } catch (error) {
      setRegistryNotice(String(error))
    } finally {
      setRegistryBusy(false)
    }
  }

  async function openPreview(id: string) {
    setRegistryNotice('')
    try {
      setPreview(await api.getRegistryPackDetail(config.registry, id))
    } catch (error) {
      setRegistryNotice(String(error))
    }
  }

  async function importPack(id: string) {
    setImportingId(id)
    setRegistryNotice('')
    try {
      const imported = await api.importRegistryPack(config.registry, id)
      await refresh()
      setEdit(imported)
      activate(imported.id)
      setRegistryNotice(`已导入并自动启用「${imported.name}」`)
    } catch (error) {
      setRegistryNotice(String(error))
    } finally {
      setImportingId('')
    }
  }

  return (
    <div className="groups">
      <Group
        title="听写整理风格"
        subtitle="点击任意卡片立即切换并自动保存，也可在系统托盘随时切换。"
      >
        <div className="style-card-grid">
          {styles.map(style => {
            const presetMeta = presets.find(p => p.id === style.id)
            const active = config.active_style === style.id
            return (
              <button
                key={style.id}
                type="button"
                className={active ? 'choice-card active' : 'choice-card'}
                onClick={() => {
                  activate(style.id)
                  select(style)
                }}
              >
                <div className="card-title-row">
                  <strong>{style.name}</strong>
                  {active ? (
                    <span className="badge active">使用中</span>
                  ) : style.builtin ? (
                    <span className="badge">内置</span>
                  ) : (
                    <span className="badge">自定义</span>
                  )}
                </div>
                <span>
                  {presetMeta?.desc ??
                    (style.prompt.replace(/\s+/g, ' ').slice(0, 44) || '自定义 Prompt 风格')}
                </span>
              </button>
            )
          })}
          <button
            type="button"
            className={!edit.id ? 'choice-card dashed active' : 'choice-card dashed'}
            onClick={() => select(empty)}
          >
            <strong>＋ 新建自定义风格</strong>
            <span>自由编写专属 Prompt，不与内置规则冲突</span>
          </button>
        </div>
      </Group>

      <Group
        title={edit.id ? `编辑风格：${edit.name || '未命名'}` : '新建自定义风格'}
        subtitle={
          edit.id
            ? '修改名称或 Prompt 后自动保存；支持 {{HOTWORDS}} 热词占位符。'
            : '填写名称与 Prompt 后点击创建，将自动设为当前使用风格。'
        }
      >
        <Field label="风格名称">
          <input
            maxLength={80}
            placeholder="例如：中度口语清理、工作汇报、技术文档"
            value={edit.name}
            onChange={e => editField({ name: e.target.value })}
          />
        </Field>
        <Field
          label="System Prompt（Markdown）"
          hint={
            edit.id === 'none'
              ? '「不整理」风格会跳过大模型，直接输出经本地热词处理后的文本。'
              : '提示词直接发给大模型，无任何隐藏预设叠加。'
          }
        >
          <textarea
            rows={10}
            className="mono"
            placeholder="输入你的整理要求，例如去口癖、分段、保留专有名词…"
            value={edit.prompt}
            onChange={e => editField({ prompt: e.target.value })}
          />
        </Field>
        <div className="actions">
          {!edit.id && (
            <button
              type="button"
              className="primary"
              disabled={busy || !edit.name.trim() || !edit.prompt.trim()}
              onClick={() =>
                void run(() => api.saveStyle(null, edit.name, edit.prompt), true)
              }
            >
              创建并设为当前风格
            </button>
          )}
          {edit.id && config.active_style !== edit.id && (
            <button
              type="button"
              className="primary"
              onClick={() => activate(edit.id)}
            >
              设为当前使用风格
            </button>
          )}
          {edit.id && (
            <button
              type="button"
              className="secondary-btn"
              disabled={busy}
              onClick={() => void run(() => api.copyStyle(edit.id), true)}
            >
              复制一份
            </button>
          )}
          {edit.builtin && (
            <button
              type="button"
              className="secondary-btn"
              disabled={busy}
              onClick={() => void run(() => api.resetStyle(edit.id))}
            >
              重置默认
            </button>
          )}
          {edit.id && (
            <button
              type="button"
              className="danger"
              disabled={busy}
              onClick={() => {
                if (!confirm) {
                  setConfirm(true)
                  return
                }
                void run(async () => {
                  const active = await api.deleteStyle(edit.id)
                  if (config.active_style === edit.id) activate(active)
                  return styles.find(style => style.id === active && style.id !== edit.id) ?? empty
                })
              }}
            >
              {confirm ? '确认删除' : '删除'}
            </button>
          )}
          {notice && (
            <output
              className={
                notice.includes('失败') || notice.includes('不能')
                  ? 'inline-status error'
                  : 'inline-status ok'
              }
            >
              {notice}
            </output>
          )}
        </div>
        {deleted.length > 0 && (
          <div className="actions restore">
            <select
              className="compact-select"
              aria-label="已删除的内置风格"
              value={restoreId || deleted[0].id}
              onChange={e => setRestoreId(e.target.value)}
            >
              {deleted.map(style => (
                <option key={style.id} value={style.id}>
                  {style.name}
                </option>
              ))}
            </select>
            <button
              type="button"
              className="secondary-btn"
              disabled={busy}
              onClick={() =>
                void run(async () => {
                  const result = await api.resetStyle(restoreId || deleted[0].id)
                  setRestoreId('')
                  return result
                })
              }
            >
              恢复内置风格
            </button>
          </div>
        )}
      </Group>

      <Group title="样例试跑" subtitle="即时用当前编辑框 Prompt 与已配置的整理模型测试效果。">
        <div className="chip-row">
          <span className="chip-label">快捷样例：</span>
          {SAMPLE_PRESETS.map((text, idx) => (
            <button
              key={idx}
              type="button"
              className={sample === text ? 'chip active' : 'chip'}
              onClick={() => setSample(text)}
            >
              口语样例 {idx + 1}
            </button>
          ))}
        </div>
        <Field label="模拟转写原文">
          <textarea rows={3} value={sample} onChange={e => setSample(e.target.value)} />
        </Field>
        <AsyncButton
          label="试跑当前 Prompt"
          action={() => api.tryStyle(config, edit.id || 'sample', edit.prompt, sample)}
        />
      </Group>

      <Group
        title="在线风格资源库"
        subtitle="兼容 OpenLess 风格包公开接口，导入后自动适配 {{HOTWORDS}} 并立即启用。"
      >
        <Field label="资源库源">
          <select
            value={isBuiltinRegistry ? OPENLESS_REGISTRY : '__custom__'}
            onChange={e => {
              const v = e.target.value
              onRegistryChange(
                { ...config.registry, url: v === '__custom__' ? '' : v },
                true,
              )
            }}
          >
            <option value={OPENLESS_REGISTRY}>OpenLess 社区资源库（https://apic.openless.top）</option>
            <option value="__custom__">自定义兼容资源库地址…</option>
          </select>
        </Field>
        {!isBuiltinRegistry && (
          <Field label="自定义资源库 URL">
            <input
              value={config.registry.url}
              placeholder="https://apic.openless.top"
              onChange={e => onRegistryChange({ ...config.registry, url: e.target.value })}
            />
          </Field>
        )}
        <ProxyFields
          value={config.registry.proxy}
          onChange={proxy => onRegistryChange({ ...config.registry, proxy }, true)}
        />
        <div className="registry-bar">
          <input
            value={query}
            placeholder="搜索场景或风格（如 商务、繁体、汇报）"
            onChange={e => setQuery(e.target.value)}
            onKeyDown={e => {
              if (e.key === 'Enter') void fetchPacks()
            }}
          />
          <Segmented<'popular' | 'latest'>
            ariaLabel="排序方式"
            value={sort}
            options={[
              { value: 'popular', label: '热门' },
              { value: 'latest', label: '最新' },
            ]}
            onChange={setSort}
          />
          <button
            type="button"
            className="primary"
            disabled={registryBusy}
            onClick={() => void fetchPacks()}
          >
            {registryBusy ? '加载中…' : '浏览资源库'}
          </button>
        </div>
        {registryNotice && <output className="inline-status ok">{registryNotice}</output>}
        {preview && (
          <div className="pack-preview">
            <div className="actions history-header">
              <strong>预览：{preview.name}</strong>
              <button type="button" className="secondary-btn" onClick={() => setPreview(null)}>
                关闭预览
              </button>
            </div>
            <pre className="mono">{preview.prompt}</pre>
          </div>
        )}
        {packs.length > 0 && (
          <div className="pack-list">
            {packs.map(pack => (
              <div className="pack-card" key={pack.id}>
                <div className="pack-head">
                  <div className="pack-title">
                    <strong>{pack.name}</strong>
                    <small className="muted">
                      @{pack.authorLogin || 'unknown'} · v{pack.version || '1.0'} · ↓
                      {pack.downloadCount}
                    </small>
                  </div>
                  <div className="actions">
                    <button
                      type="button"
                      className="secondary-btn"
                      disabled={importingId === pack.id}
                      onClick={() => void openPreview(pack.id)}
                    >
                      预览
                    </button>
                    <button
                      type="button"
                      className="primary"
                      disabled={importingId === pack.id}
                      onClick={() => void importPack(pack.id)}
                    >
                      {importingId === pack.id ? '导入中…' : '导入并启用'}
                    </button>
                  </div>
                </div>
                {pack.description && <p className="muted pack-desc">{pack.description}</p>}
                {pack.tags.length > 0 && (
                  <div className="pack-tags">
                    {pack.tags.slice(0, 6).map(tag => (
                      <span className="tag" key={tag}>
                        {tag}
                      </span>
                    ))}
                  </div>
                )}
              </div>
            ))}
          </div>
        )}
      </Group>
    </div>
  )
}
