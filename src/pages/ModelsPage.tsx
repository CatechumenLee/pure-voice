import { useState } from 'react'
import { api } from '../api'
import {
  Field,
  ModelPicker,
  ProbeButton,
  ProxyFields,
  SecretInput,
  Switch,
} from '../fields'
import type { Asr, Config, Llm, LlmProfile } from '../types'

const ASR_ENDPOINT_PRESETS = [
  { label: '中国内地（北京 · 推荐）', url: 'wss://dashscope.aliyuncs.com/api-ws/v1/inference' },
  { label: '国际站（新加坡）', url: 'wss://dashscope-intl.aliyuncs.com/api-ws/v1/inference' },
]

const ASR_MODEL_PRESETS = [
  'qwen-audio-3.1-asr-flash-streaming',
  'fun-asr-realtime',
  'paraformer-realtime-v2',
  'paraformer-realtime-8k-v2',
  'qwen3-asr-flash-realtime',
]

interface LlmProviderSpec {
  id: 'aliyun' | 'deepseek' | 'custom'
  name: string
  tag: string
  desc: string
  defaultBaseUrl: string
  defaultModel: string
  presets: string[]
  keyPlaceholder: string
}

const LLM_PROVIDERS: LlmProviderSpec[] = [
  {
    id: 'aliyun',
    name: '阿里云百炼',
    tag: '速度快',
    desc: '通义千问 Flash / Plus，可与语音识别共用 Key',
    defaultBaseUrl: 'https://dashscope.aliyuncs.com/compatible-mode/v1',
    defaultModel: 'qwen3.8-flash',
    presets: ['qwen3.8-flash', 'qwen-flash', 'qwen-turbo-latest', 'qwen-plus-latest', 'deepseek-v3.2'],
    keyPlaceholder: '输入阿里云百炼 API Key (sk-...)',
  },
  {
    id: 'deepseek',
    name: 'DeepSeek',
    tag: '高性价比',
    desc: 'DeepSeek 官方 API，中文语义整理稳健',
    defaultBaseUrl: 'https://api.deepseek.com/v1',
    defaultModel: 'deepseek-chat',
    presets: ['deepseek-chat', 'deepseek-reasoner'],
    keyPlaceholder: '输入 DeepSeek API Key (sk-...)',
  },
  {
    id: 'custom',
    name: '自定义 OpenAI 兼容',
    tag: '自由扩展',
    desc: '硅基流动、OpenRouter、本地服务等兼容接口',
    defaultBaseUrl: '',
    defaultModel: '',
    presets: [],
    keyPlaceholder: '输入 API Key（本地服务可留空）',
  },
]

const SKIP_OPTIONS = [
  { value: 0, label: '不跳过（全部整理）' },
  { value: 4, label: '≤ 4 字跳过' },
  { value: 6, label: '≤ 6 字跳过（推荐）' },
  { value: 10, label: '≤ 10 字跳过' },
  { value: 15, label: '≤ 15 字跳过' },
  { value: 20, label: '≤ 20 字跳过' },
]

const TIMEOUT_OPTIONS = [5, 10, 15, 30, 60]

type DrawerTarget = 'asr-aliyun' | 'llm-aliyun' | 'llm-deepseek' | 'llm-custom' | null

export default function ModelsPage({
  config,
  onAsrChange,
  onLlmChange,
}: {
  config: Config
  onAsrChange: (asr: Asr, immediate?: boolean) => void
  onLlmChange: (llm: Llm, immediate?: boolean) => void
}) {
  const [drawer, setDrawer] = useState<DrawerTarget>(null)

  const asr = config.asr
  const llm = config.llm

  function getProfile(id: LlmProviderSpec['id']): LlmProfile {
    const spec = LLM_PROVIDERS.find(p => p.id === id)!
    const saved = llm.profiles?.[id]
    if (llm.provider === id) {
      return {
        base_url: llm.base_url || saved?.base_url || spec.defaultBaseUrl,
        model: llm.model || saved?.model || spec.defaultModel,
        api_key: llm.api_key || saved?.api_key || '',
        proxy: llm.proxy ?? saved?.proxy ?? { mode: 'direct', url: '' },
      }
    }
    return {
      base_url: saved?.base_url || spec.defaultBaseUrl,
      model: saved?.model || spec.defaultModel,
      api_key: saved?.api_key ?? '',
      proxy: saved?.proxy ?? { mode: 'direct', url: '' },
    }
  }

  function updateLlmProfile(id: LlmProviderSpec['id'], patch: Partial<LlmProfile>, immediate = false) {
    const current = getProfile(id)
    const updated: LlmProfile = { ...current, ...patch }
    const profiles = { ...(llm.profiles ?? {}), [id]: updated }
    if (llm.provider === id) {
      onLlmChange(
        {
          ...llm,
          base_url: updated.base_url,
          model: updated.model,
          api_key: updated.api_key,
          proxy: updated.proxy,
          profiles,
        },
        immediate,
      )
    } else {
      onLlmChange({ ...llm, profiles }, immediate)
    }
  }

  function activateLlmChannel(value: string) {
    if (value === '__disabled__') {
      onLlmChange({ ...llm, enabled: false }, true)
      return
    }
    const [providerId, ...modelParts] = value.split('::')
    const id = (LLM_PROVIDERS.some(p => p.id === providerId) ? providerId : 'custom') as LlmProviderSpec['id']
    const model = modelParts.join('::')
    const profile = getProfile(id)
    const nextProfile = { ...profile, model: model || profile.model }
    const profiles = { ...(llm.profiles ?? {}), [id]: nextProfile }
    onLlmChange(
      {
        ...llm,
        enabled: true,
        provider: id,
        base_url: nextProfile.base_url,
        model: nextProfile.model,
        api_key: nextProfile.api_key,
        proxy: nextProfile.proxy,
        profiles,
      },
      true,
    )
  }

  // 构建全局「默认文本整理模型」下拉选项
  const llmSelectValue = llm.enabled ? `${llm.provider}::${llm.model}` : '__disabled__'
  const llmQuickOptions: { value: string; label: string }[] = []
  for (const spec of LLM_PROVIDERS) {
    const profile = getProfile(spec.id)
    const models = Array.from(
      new Set([
        ...(profile.model.trim() ? [profile.model.trim()] : []),
        ...spec.presets,
      ]),
    )
    for (const m of models) {
      llmQuickOptions.push({
        value: `${spec.id}::${m}`,
        label: `${spec.name} · ${m}`,
      })
    }
  }
  const hasSelectedLlm = llmSelectValue === '__disabled__' || llmQuickOptions.some(o => o.value === llmSelectValue)

  const asrModels = Array.from(new Set([asr.model, ...ASR_MODEL_PRESETS].filter(Boolean)))
  const asrConfigured = Boolean(asr.api_key.trim())
  const aliyunLlmProfile = getProfile('aliyun')

  const activeLlmSpec =
    drawer === 'llm-aliyun'
      ? LLM_PROVIDERS[0]
      : drawer === 'llm-deepseek'
        ? LLM_PROVIDERS[1]
        : drawer === 'llm-custom'
          ? LLM_PROVIDERS[2]
          : null

  const activeLlmProfile = activeLlmSpec ? getProfile(activeLlmSpec.id) : null
  const activeLlmForProbe: Llm | null =
    activeLlmSpec && activeLlmProfile
      ? {
          ...llm,
          provider: activeLlmSpec.id,
          base_url: activeLlmProfile.base_url,
          model: activeLlmProfile.model,
          api_key: activeLlmProfile.api_key,
          proxy: activeLlmProfile.proxy,
        }
      : null

  const asrPresetMatch = ASR_ENDPOINT_PRESETS.find(item => item.url === asr.url.trim())
  const asrEndpointSelect = asrPresetMatch ? asrPresetMatch.url : '__custom__'

  const tempLabel =
    llm.temperature <= 0.2 ? '精准稳定' : llm.temperature <= 0.5 ? '平衡自然' : '灵活润色'

  return (
    <div className="models-page">
      {/* 顶部全局默认模型卡（对标闪电说） */}
      <section className="hero-card">
        <div className="hero-card-head">
          <div className="hero-title">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" aria-hidden="true">
              <rect x="6" y="6" width="12" height="12" rx="2" />
              <path d="M9 2v4m6-4v4M9 18v4m6-4v4M2 9h4m-4 6h4m12-6h4m-4 6h4" />
            </svg>
            <h2>默认模型</h2>
          </div>
          <span className="status-pill">全局生效 · 自动保存</span>
        </div>

        <div className="default-models-grid">
          <Field label="语音识别模型" hint="用于实时流式语音转写，将声音变为文字">
            <select
              value={asr.model}
              onChange={e => onAsrChange({ ...asr, model: e.target.value }, true)}
            >
              {asrModels.map(m => (
                <option key={m} value={m}>
                  阿里云百炼 · {m}
                </option>
              ))}
            </select>
          </Field>

          <Field label="文本整理模型" hint="按你选择的风格自动去口癖、修正错词并排版">
            <select
              value={llmSelectValue}
              onChange={e => activateLlmChannel(e.target.value)}
            >
              <option value="__disabled__">不使用大模型（直接输出识别原文）</option>
              {!hasSelectedLlm && (
                <option value={llmSelectValue}>
                  {llm.provider} · {llm.model || '未选择模型'}
                </option>
              )}
              {llmQuickOptions.map(opt => (
                <option key={opt.value} value={opt.value}>
                  {opt.label}
                </option>
              ))}
            </select>
          </Field>
        </div>
      </section>

      {/* 语音识别服务商 */}
      <section className="vendor-section">
        <h3>语音识别服务商</h3>
        <div className="vendor-grid">
          <button
            type="button"
            className={drawer === 'asr-aliyun' ? 'vendor-card selected' : 'vendor-card'}
            onClick={() => setDrawer(drawer === 'asr-aliyun' ? null : 'asr-aliyun')}
          >
            <div className="vendor-top">
              <div className="vendor-ident">
                <span className="vendor-avatar aliyun">云</span>
                <strong>阿里云百炼</strong>
                <span className="tag-soft">推荐 · 真流式</span>
              </div>
              <span className={asrConfigured ? 'dot online' : 'dot'} title={asrConfigured ? '已配置' : '未配置'} />
            </div>
            <div className="vendor-foot">
              <span>{asrConfigured ? `当前模型：${asr.model}` : '未配置 · 点击填入百炼 API Key'}</span>
              <span className="chevron">{drawer === 'asr-aliyun' ? '收起' : '配置 ›'}</span>
            </div>
          </button>
        </div>

        {drawer === 'asr-aliyun' && (
          <div className="config-drawer">
            <div className="drawer-head">
              <div>
                <strong>配置阿里云百炼 · 流式语音识别</strong>
                <p>支持自动获取模型与真实 WebSocket 连通性测试，所有修改自动保存。</p>
              </div>
              <button type="button" className="ghost-btn" onClick={() => setDrawer(null)}>
                收起
              </button>
            </div>

            <Field
              label="API Key"
              extra={
                aliyunLlmProfile.api_key && aliyunLlmProfile.api_key !== asr.api_key ? (
                  <button
                    type="button"
                    className="chip-btn"
                    onClick={() => onAsrChange({ ...asr, api_key: aliyunLlmProfile.api_key }, true)}
                  >
                    复用文本整理的阿里云 Key
                  </button>
                ) : undefined
              }
            >
              <SecretInput
                value={asr.api_key}
                placeholder="sk-xxxxxxxxxxxxxxxx"
                onChange={api_key => onAsrChange({ ...asr, api_key })}
              />
            </Field>

            <div className="grid">
              <Field label="接入节点">
                <select
                  value={asrEndpointSelect}
                  onChange={e => {
                    const v = e.target.value
                    onAsrChange({ ...asr, url: v === '__custom__' ? '' : v }, true)
                  }}
                >
                  {ASR_ENDPOINT_PRESETS.map(item => (
                    <option key={item.url} value={item.url}>
                      {item.label}
                    </option>
                  ))}
                  <option value="__custom__">自定义 WebSocket 地址…</option>
                </select>
              </Field>

              <Field label="Workspace ID（选填）">
                <input
                  value={asr.workspace_id}
                  placeholder="默认空间请留空"
                  onChange={e => onAsrChange({ ...asr, workspace_id: e.target.value })}
                />
              </Field>
            </div>

            {asrEndpointSelect === '__custom__' && (
              <Field label="自定义 WebSocket URL">
                <input
                  value={asr.url}
                  placeholder="wss://dashscope.aliyuncs.com/api-ws/v1/inference"
                  onChange={e => onAsrChange({ ...asr, url: e.target.value })}
                />
              </Field>
            )}

            <ModelPicker
              label="识别模型"
              value={asr.model}
              presets={ASR_MODEL_PRESETS}
              placeholder="例如 qwen-audio-3.1-asr-flash-streaming"
              onChange={model => onAsrChange({ ...asr, model }, true)}
              onFetch={async () => {
                const catalog = await api.fetchAsrModels(asr)
                return { models: catalog.models, note: catalog.note }
              }}
            />

            <ProxyFields value={asr.proxy} onChange={proxy => onAsrChange({ ...asr, proxy }, true)} />
            <ProbeButton label="测试语音识别连通性" action={() => api.testAsr(asr)} />
          </div>
        )}
      </section>

      {/* 文本整理服务商 */}
      <section className="vendor-section">
        <h3>文本整理服务商</h3>
        <div className="vendor-grid">
          {LLM_PROVIDERS.map(spec => {
            const profile = getProfile(spec.id)
            const configured = Boolean(profile.api_key.trim() || (spec.id === 'custom' && profile.base_url.trim()))
            const isCurrent = llm.enabled && llm.provider === spec.id
            const target: DrawerTarget =
              spec.id === 'aliyun' ? 'llm-aliyun' : spec.id === 'deepseek' ? 'llm-deepseek' : 'llm-custom'
            return (
              <button
                key={spec.id}
                type="button"
                className={drawer === target ? 'vendor-card selected' : 'vendor-card'}
                onClick={() => setDrawer(drawer === target ? null : target)}
              >
                <div className="vendor-top">
                  <div className="vendor-ident">
                    <span className={`vendor-avatar ${spec.id}`}>
                      {spec.id === 'aliyun' ? '云' : spec.id === 'deepseek' ? 'DS' : 'AI'}
                    </span>
                    <strong>{spec.name}</strong>
                    {isCurrent ? (
                      <span className="tag-soft active">当前使用</span>
                    ) : (
                      <span className="tag-soft">{spec.tag}</span>
                    )}
                  </div>
                  <span className={configured ? 'dot online' : 'dot'} title={configured ? '已配置' : '未配置'} />
                </div>
                <div className="vendor-foot">
                  <span>
                    {configured
                      ? `模型：${profile.model || '点击选择模型'}`
                      : spec.desc}
                  </span>
                  <span className="chevron">{drawer === target ? '收起' : '配置 ›'}</span>
                </div>
              </button>
            )
          })}
        </div>

        {activeLlmSpec && activeLlmProfile && activeLlmForProbe && (
          <div className="config-drawer" key={activeLlmSpec.id}>
            <div className="drawer-head">
              <div>
                <strong>配置 {activeLlmSpec.name} · 文本整理</strong>
                <p>{activeLlmSpec.desc}</p>
              </div>
              <div className="actions">
                {!(llm.enabled && llm.provider === activeLlmSpec.id) && (
                  <button
                    type="button"
                    className="primary"
                    onClick={() =>
                      activateLlmChannel(
                        `${activeLlmSpec.id}::${activeLlmProfile.model || activeLlmSpec.defaultModel}`,
                      )
                    }
                  >
                    设为默认整理服务
                  </button>
                )}
                <button type="button" className="ghost-btn" onClick={() => setDrawer(null)}>
                  收起
                </button>
              </div>
            </div>

            <Field
              label="API Key"
              extra={
                activeLlmSpec.id === 'aliyun' && asr.api_key && asr.api_key !== activeLlmProfile.api_key ? (
                  <button
                    type="button"
                    className="chip-btn"
                    onClick={() => updateLlmProfile('aliyun', { api_key: asr.api_key }, true)}
                  >
                    复用语音识别的阿里云 Key
                  </button>
                ) : undefined
              }
            >
              <SecretInput
                value={activeLlmProfile.api_key}
                placeholder={activeLlmSpec.keyPlaceholder}
                onChange={api_key => updateLlmProfile(activeLlmSpec.id, { api_key })}
              />
            </Field>

            {activeLlmSpec.id === 'custom' ? (
              <Field label="Base URL" hint="OpenAI 兼容接口地址，无需末尾 /chat/completions">
                <input
                  value={activeLlmProfile.base_url}
                  placeholder="https://api.siliconflow.cn/v1"
                  onChange={e => updateLlmProfile('custom', { base_url: e.target.value })}
                />
              </Field>
            ) : (
              <details className="advanced">
                <summary>接口地址：{activeLlmProfile.base_url || activeLlmSpec.defaultBaseUrl}</summary>
                <div className="advanced-body">
                  <Field label="Base URL（可覆盖为自定义代理或地域节点）">
                    <input
                      value={activeLlmProfile.base_url}
                      placeholder={activeLlmSpec.defaultBaseUrl}
                      onChange={e => updateLlmProfile(activeLlmSpec.id, { base_url: e.target.value })}
                    />
                  </Field>
                </div>
              </details>
            )}

            <ModelPicker
              label="整理模型"
              value={activeLlmProfile.model}
              presets={activeLlmSpec.presets}
              placeholder={activeLlmSpec.defaultModel || '输入模型 ID'}
              onChange={model => updateLlmProfile(activeLlmSpec.id, { model }, true)}
              onFetch={async () => {
                const models = await api.fetchLlmModels(activeLlmForProbe)
                return { models, note: `已从 ${activeLlmSpec.name} 获取 ${models.length} 个可用模型` }
              }}
            />

            <ProxyFields
              value={activeLlmProfile.proxy}
              onChange={proxy => updateLlmProfile(activeLlmSpec.id, { proxy }, true)}
            />
            <ProbeButton
              label={`测试 ${activeLlmSpec.name} 连通性`}
              action={() => api.testLlm(activeLlmForProbe)}
            />
          </div>
        )}
      </section>

      {/* 整理策略精简卡片 */}
      <section className="vendor-section">
        <h3>整理策略</h3>
        <div className="setting-card">
          <div className="setting-row">
            <div>
              <strong>短句跳过大模型</strong>
              <p>像“好的”“收到”这类短口语直接上屏更快</p>
            </div>
            <select
              className="compact-select"
              value={llm.short_text_skip_chars}
              onChange={e => onLlmChange({ ...llm, short_text_skip_chars: Number(e.target.value) }, true)}
            >
              {!SKIP_OPTIONS.some(o => o.value === llm.short_text_skip_chars) && (
                <option value={llm.short_text_skip_chars}>≤ {llm.short_text_skip_chars} 字跳过</option>
              )}
              {SKIP_OPTIONS.map(o => (
                <option key={o.value} value={o.value}>
                  {o.label}
                </option>
              ))}
            </select>
          </div>

          <div className="setting-row">
            <div>
              <strong>请求超时</strong>
              <p>模型无响应时的最长等待时间</p>
            </div>
            <select
              className="compact-select"
              value={llm.timeout_secs}
              onChange={e => onLlmChange({ ...llm, timeout_secs: Number(e.target.value) }, true)}
            >
              {!TIMEOUT_OPTIONS.includes(llm.timeout_secs) && (
                <option value={llm.timeout_secs}>{llm.timeout_secs} 秒</option>
              )}
              {TIMEOUT_OPTIONS.map(sec => (
                <option key={sec} value={sec}>
                  {sec} 秒
                </option>
              ))}
            </select>
          </div>

          <div className="setting-row stack-mobile">
            <div>
              <strong>生成温度（{llm.temperature.toFixed(1)} · {tempLabel}）</strong>
              <p>建议 0.1~0.2，减少自由发挥与脑补</p>
            </div>
            <input
              type="range"
              className="slider compact-slider"
              min={0}
              max={1}
              step={0.1}
              value={Math.min(1, Math.max(0, llm.temperature))}
              onChange={e => onLlmChange({ ...llm, temperature: Number(e.target.value) }, true)}
            />
          </div>

          <div className="setting-row">
            <Switch
              label="整理失败或超时时自动输出原文"
              hint="即使大模型偶发异常，也确保你说的话正常上屏"
              checked={llm.fallback_to_raw_on_error}
              onChange={fallback_to_raw_on_error =>
                onLlmChange({ ...llm, fallback_to_raw_on_error }, true)
              }
            />
          </div>
        </div>
      </section>
    </div>
  )
}
