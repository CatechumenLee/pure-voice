# PureVoice

PureVoice 是一款轻量、纯粹的 Windows 在线 AI 语音输入法（Tauri 2 + Rust，MIT License）。

专注做好最核心的一件事：**按下说话 → 在线流式实时转写 → 按你自定义的 Prompt 整理 → 无痕上屏**。不含离线模型、资料库、聊天助理或多余插件。

## 核心特性

- **极速真流式在线识别**：接入阿里云百炼 DashScope 双工 WebSocket（支持 `qwen-audio-3.1-asr-flash-streaming`、`fun-asr-realtime`、`paraformer-realtime-v2` 等），边说边传 16kHz PCM，松手约 0.3 秒收尾。
- **多渠道在线文本整理**：内置 **阿里云百炼**、**DeepSeek 官方** 与 **自定义 OpenAI 兼容接口**，各渠道独立保存 API Key 与模型，支持一键 **自动获取模型** 与带耗时反馈的 **连通性测试**；支持短句跳过大模型与失败降级直出原文。
- **完全自由的整理风格**：内置「不整理 / 轻度 / 中度 / 深度」四套独立 Markdown Prompt，全部可直接编辑、新建、复制、删除或重置，无隐藏叠加规则；内置在线风格资源库（默认兼容 `https://apic.openless.top`），支持搜索、预览、一键导入并自动适配 `{{HOTWORDS}}` 与参考示例。
- **顺手的热键与无痕上屏**：Win32 底层键鼠钩子 + 轮询双保险，支持单按 `RAlt`（自动防激活系统菜单）、组合键、鼠标中键、混合/切换/按住三种模式及 `Esc` 取消；上屏自动屏蔽 `Win+V` 剪贴板历史并还原原有剪贴板多格式内容。
- **清爽桌面体验与本机统计**：全自动保存；打开即见按日期分组的历史记录（标注所在应用与窗口/文件名、支持搜索、筛选与原文对比）；内置年度使用活动热力图、预计节省时间与常用应用统计；支持浅色/深色/跟随系统主题与静默启动。

## 快速开始

### 环境要求

- Windows 10 / 11（Windows 11 已预装 WebView2 Runtime；Windows 10 若缺失需安装 Microsoft Edge WebView2 Runtime）
- Node.js 20+
- Rust stable (`x86_64-pc-windows-msvc`) + Visual Studio 2022 C++ Build Tools（含 Windows SDK）

### 本地运行与构建

```powershell
npm install
npm run tauri dev
```

测试与构建可执行文件：

```powershell
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri build -- --no-bundle
```

## 数据与隐私

- 配置文件与 API Key 仅保存在本机 `%APPDATA%\PureVoice\config.toml`，绝不上传第三方云同步。
- 风格文件（`styles/*.md`）、热词规则（`hotwords.txt`）、历史记录（`history.jsonl`）与使用统计（`stats.json`）均保存在本机数据目录；开发测试可通过环境变量 `PUREVOICE_DATA_DIR` 指定隔离目录。

## License

[MIT](./LICENSE)
