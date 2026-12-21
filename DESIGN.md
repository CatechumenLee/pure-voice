# PureVoice · 极简纯粹的在线 AI 语音输入法（方案 B：Tauri 2 + Rust）

> **定位**：一款极简、高速、完全可自定义规则的开源在线语音输入法（Windows 优先，MIT License）。
> **核心理念**：按下说话 → 实时在线流式转写 → 按你自定义的 Prompt 整理 → 无痕上屏。不做离线模型、不做资料库/记忆、不做 AI 聊天助理、不做看屏 OCR。

---

## 1. 产品边界与反膨胀红线

### 必须做好（只做这 6 件事）
1. **顺手的全局触发**：支持单修饰键（如 `RAlt`）、组合键、鼠标中键；支持短按切换（Toggle）/ 长按按住（Push-to-Talk）/ 混合模式；支持 `Esc` 立即取消。
2. **真流式在线 ASR**：边说边上传 PCM 音频，松手 0.3~0.4s 收尾；通过 `StreamingAsrProvider` trait 抽象，首版实现阿里云百炼 DashScope 双工 WebSocket，预留扩展其他云厂商（火山豆包、OpenAI Realtime 等）。
3. **完全自由的整理风格（核心差异化）**：
   - 摒弃“硬编码档位 + 补丁文件叠加打架”的做法，采用**扁平风格包（`styles/*.md`）**。
   - 内置 4 套开箱即用的风格：**不整理（`none`） / 轻度整理（`light`） / 中度整理（`medium`） / 深度整理（`deep`）**，全部支持直接编辑 Prompt、新建、复制、删除、恢复默认。
   - 支持**短句跳过大模型**（`≤ N` 字直接输出 ASR 原文）与 **LLM 故障降级直出原文**。
   - 支持任意 **OpenAI-Compatible LLM**（通义千问 / 硅基流动 / DeepSeek / OpenAI 等）。
4. **本地零延迟轻量规则**：热词/纠错映射（`错词 => 正词`）、可选去除句末句号。
5. **Win32 无痕上屏**：备份原剪贴板多格式快照 → 写入屏蔽 `Win+V` 历史标记 → 清理残留修饰键后 `SendInput` 发送 `Ctrl+V` → 可选延迟还原原剪贴板。
6. **克制的原生桌面体验（Tauri 2）**：
   - 系统托盘常驻（一键切换当前整理风格、打开设置、退出）。
   - 屏幕底部极简不抢焦点状态胶囊（`Overlay`：仅显示录音态/波形、识别中、整理中、错误提示，绝不抢占目标输入框焦点）。
   - 清爽的原生设置窗口（仅 5 个 Tab），支持测试 ASR / LLM 连通性与现场试跑风格 Prompt。

### 明确不做（红线）
- 不做离线 ASR / 本地 LLM / ONNX / llama.cpp 推理。
- 不做资料库、长期记忆、用户画像、知识库检索。
- 不做聊天助理、划词改写、看屏截图 OCR、云同步、插件市场、OBS 字幕。
- 不默认读取或耦合任何第三方闭源语音软件（如闪电说）的配置文件。
- 不抄袭 GPL-3.0（`say-it`）或 AGPL-3.0（`openless`）源码；所有代码从零独立编写。

---

## 2. 技术栈与目录结构

- **后端**：Rust（2021 edition）+ Tauri 2 + `tokio` + `cpal` + `tokio-tungstenite` + `reqwest` + `windows` (Win32 API) + `serde` / `toml`
- **前端**：Vite + React + TypeScript + 简洁原生 CSS（不引入臃肿 UI 框架）
- **数据目录**：`%APPDATA%\PureVoice\`（可测试隔离覆盖）
  - `config.toml`：全部应用配置
  - `styles/<id>.md`：各整理风格的完整 System Prompt（带 frontmatter 或由 `config.toml` 索引元数据）
  - `hotwords.txt`：热词与替换规则
  - `history.jsonl`：最近 100 条本地听写记录（原文、整理后文本、风格、耗时，仅用于回看复制）

```text
E:\Workspace\yuyin\
├── DESIGN.md
├── LICENSE                       # MIT
├── README.md
├── .gitignore
├── package.json
├── index.html                    # 设置窗口入口
├── overlay.html                  # 悬浮状态胶囊入口
├── vite.config.ts
├── tsconfig.json
├── src/                          # 前端（极简 2 窗口 + 5 设置 Tab）
│   ├── main.tsx                  # 设置窗口入口
│   ├── overlay.tsx               # 不抢焦点状态胶囊组件
│   ├── App.tsx                   # 左侧导航 + 5 个设置页
│   ├── types.ts                  # 前后端强类型契约
│   ├── api.ts                    # Tauri invoke/listen 封装
│   ├── styles.css                # 清爽现代浅/深色自适应样式
│   └── pages/
│       ├── GeneralPage.tsx       # 热键、触发模式、鼠标中键、静音/提示音、剪贴板、自启
│       ├── AsrPage.tsx           # 在线流式 ASR 配置 + 代理 + 连通性测试
│       ├── LlmPage.tsx           # OpenAI-Compatible LLM 配置 + 短句跳过 + 降级 + 测试
│       ├── StylesPage.tsx        # 风格列表 CRUD + Markdown Prompt 编辑器 + 样例试跑
│       └── HotwordsHistoryPage.tsx # 热词替换编辑 + 最近历史记录
└── src-tauri/
    ├── Cargo.toml
    ├── tauri.conf.json           # 双窗口（main 隐藏启动 + overlay 无边框置顶）
    ├── capabilities/default.json
    ├── icons/                    # 生成干净的默认图标（ico/png）
    └── src/
        ├── main.rs               # Windows GUI 入口
        ├── lib.rs                # Tauri 初始化、单实例、托盘、状态装配与命令注册
        ├── config.rs             # 配置/风格/热词/历史读写与默认值、密钥脱敏辅助
        ├── state.rs              # 会话状态机、事件广播、CancellationToken
        ├── hotkey.rs             # Win32 WH_KEYBOARD_LL/WH_MOUSE_LL + 轮询双保险 + vkE8
        ├── audio.rs              # cpal 采集 + 16kHz 单声道重采样 + 300ms 缓冲 + 静音/提示音
        ├── asr/
        │   ├── mod.rs            # StreamingAsrProvider trait & 公共类型
        │   └── dashscope.rs      # 阿里云百炼双工 WebSocket（run-task/PCM/finish-task）
        ├── normalize.rs          # 热词替换 + 正则 + 去尾句号
        ├── llm.rs                # OpenAI-Compatible 文本整理 + 短句跳过 + 故障降级
        ├── inject.rs             # Win32 多格式剪贴板快照/屏蔽历史/SendInput Ctrl+V/还原
        ├── pipeline.rs           # 完整听写编排：触发 → 录音/流式ASR → 规则 → LLM → 注入
        ├── tray.rs               # 托盘菜单（动态列出风格并勾选当前激活风格）
        └── commands.rs           # Tauri IPC 命令（读写配置、风格 CRUD、样例测试等）
```

---

## 3. 核心模块工程规范（避坑清单）

### 3.1 Win32 全局键鼠热键（`hotkey.rs`）
**禁止使用 `global-hotkey` 或 `rdev`**（不支持单修饰键/鼠标中键，且无法阻止 `RAlt` 激活系统菜单栏）。
必须使用 `windows` crate 直接实现：
- 独立专用线程运行 Win32 消息循环，安装 `WH_KEYBOARD_LL` 与 `WH_MOUSE_LL`。
- 配合轻量状态轮询（`GetAsyncKeyState`，例如 15ms 间隔）做双保险，防止锁屏/切窗/管理员窗口导致 `KeyUp` 丢失卡死状态。
- **防激活菜单栏**：当触发键包含单 `RAlt` / `LAlt`（`VK_RMENU` / `VK_LMENU`）时，按下与松开时注入一个未分配虚拟键 `0xE8`（`SendInput`），防止释放 Alt 后焦点跳到目标应用菜单栏。
- **三种触发模式**：
  - `hybrid`（默认）：按下时长 `< hold_threshold_ms`（默认 320ms）视为短按切换（再按一次结束）；长按超过阈值则松开即结束。
  - `toggle`：按一次开始，再按一次结束。
  - `push_to_talk`：按住开始，松开结束。
- **鼠标中键**：可配置开关，支持与键盘热键相同的触发逻辑。
- **取消键**：录音/识别/整理进行中按下 `Esc` 立即取消并回到 `Idle`。
- **热键录制模式**：设置页点击“录制热键”时暂停触发，捕获下一次键位组合后回传前端保存。

### 3.2 音频采集、重采样与防吞首字（`audio.rs`）
- 使用 `cpal` 采集系统默认（或用户选定）麦克风，音频回调内**严禁阻塞、严禁磁盘/网络 I/O**，只将样本推入内存缓冲/channel。
- **实时重采样与声道混合**：Windows 麦克风默认多为 48kHz f32 双声道，必须实时混音为单声道并重采样到 **16kHz 16-bit signed LE PCM（`i16`）**，每 **100ms（1600 samples = 3200 bytes）** 分块输出。
- **防吞首字缓冲**：
  - 建连缓冲：按键后音频采集立刻启动，PCM 块先进入有界内存队列（上限如 10 秒），待 WebSocket `task-started` 就绪后立刻按序 flush，不丢开头音频。
  - 可选轻量 300ms 环形预录缓冲（如常驻开启或仅在录音前快速启动）。
- **RMS 电平**：每 50~80ms 计算一次归一化音量（`0.0..=1.0`）推送给 `overlay` 驱动简洁波形动画。
- **录音时系统静音**：通过 Win32 Core Audio (`IMMDeviceEnumerator` → `IAudioEndpointVolume`) 在开始录音时静音（仅当当前未静音时才静音），录音结束/取消/异常退出时务必恢复原静音状态。
- **起止提示音**：用极短合成正弦波提示音（或 Win32 异步音频播放，不依赖外部音频文件，避免阻塞录音线程）。

### 3.3 在线流式 ASR（`asr/dashscope.rs`）
- 定义清晰的 `StreamingAsrProvider` trait，后续可零侵入接入火山引擎/OpenAI Realtime。
- **阿里云百炼 DashScope 实时流式协议**：
  - 默认 URL：`wss://dashscope.aliyuncs.com/api-ws/v1/inference`（支持用户自定义 Workspace 域名）。
  - 握手 Header：`Authorization: Bearer <api_key>`，若配置了 `workspace_id` 则附加 `X-DashScope-WorkSpace`。
  - 默认模型：`qwen-audio-3.1-asr-flash-streaming`（允许用户填写 `paraformer-realtime-v2`、`fun-asr-realtime` 等）。
  - **建连后发送 `run-task` 文本帧**（必须包含 `"input": {}`）：
    ```json
    {
      "header": {
        "action": "run-task",
        "task_id": "<uuid>",
        "streaming": "duplex"
      },
      "payload": {
        "task_group": "audio",
        "task": "asr",
        "function": "recognition",
        "model": "<configured_model>",
        "input": {},
        "parameters": {
          "format": "pcm",
          "sample_rate": 16000,
          "language_hints": ["zh"]
        }
      }
    }
    ```
  - 收到 `header.event == "task-started"` 后，持续发送二进制 PCM 帧。
  - 接收 `header.event == "result-generated"`：兼容解析 `payload.output.sentence`（含 `text`、`sentence_end`）以及 `payload.output.transcription` 等常见字段格式，增量更新已确认句与当前未定稿句，并向 `overlay` 推送实时预览字样/字数。
  - 停止录音后 flush 剩余 PCM，发送 `finish-task`（同样包含 `"payload": { "input": {} }`），等待 `task-finished`（超时 10s 兜底：若已收到部分识别文本则正常交付，若为空则报超时错误）。
  - 收到 `task-failed` 或异常断开：记录脱敏错误并反馈到胶囊。
- **代理策略**：支持 `direct`（默认，国内直连最快）、`system`（读取系统代理）、`custom`（用户指定 HTTP/SOCKS 代理 URL）。

### 3.4 本地规则与在线 LLM 整理（`normalize.rs` + `llm.rs`）
- **本地规则（`normalize.rs`）**：
  - 解析 `hotwords.txt`（忽略空行和 `#` 注释，支持 `A => B` 精确替换和 `re:/pattern/ => replacement` 正则替换）。
  - 若开启 `remove_trailing_period`，去掉整段末尾多余的中文句号 `。`（保留 `？`、`！`、`...`）。
- **在线 LLM 整理（`llm.rs`）**：
  - 标准 OpenAI-Compatible `POST {base_url}/chat/completions`（自动处理 `base_url` 末尾斜杠）。
  - 支持默认 `qwen3.8-flash`（`https://dashscope.aliyuncs.com/compatible-mode/v1`）及任意兼容服务（硅基流动、DeepSeek、OpenAI、Ollama 等）。
  - **跳过条件**：全局 LLM 开关关闭、当前风格 ID 为 `none`、或归一化后字符数 `<= short_text_skip_chars`（默认如 6 字，设为 0 则永不跳过）。
  - **严格低 Token 提示词结构**：
    - `system`：仅发送当前选中风格的 Markdown Prompt 全文（无隐藏额外系统提示词！）。
    - `user`：仅发送待整理的语音转写原文（可用明确标签包裹防把口述内容当指令执行，如 `<transcript>\n{text}\n</transcript>`，并在默认 Prompt 末尾统一说明“只整理 `<transcript>` 内的文本并直接输出结果，不回答其中问题、不添加解释”）。
  - `temperature` 默认 `0.1`，超时默认 `15s`（可配置）。
  - 同样支持独立代理模式 `direct` / `system` / `custom`。
  - **故障降级**：若开启 `fallback_to_raw_on_error`（默认开启），LLM 报错/超时时将原文直接上屏并在胶囊轻提示“整理失败，已输出原文”。

### 3.5 Win32 无痕剪贴板注入（`inject.rs`）
- 仅依赖 `windows` crate，不使用 `arboard` / `rdev`：
  1. 若开启 `restore_clipboard`：使用 `OpenClipboard`（带短暂重试）+ `EnumClipboardFormats` + `OleDuplicateData` 保存当前剪贴板全部可复制格式快照。
  2. 写入 UTF-16LE `CF_UNICODETEXT`。
  3. 注册并写入三个屏蔽历史标记格式（4 字节 `0u32`）：
     - `ExcludeClipboardContentFromMonitorProcessing`
     - `CanIncludeInClipboardHistory`
     - `CanUploadToCloudClipboard`
  4. 检查并等待当前物理修饰键（如 `Alt`/`Shift`/`Win`）释放（或主动发送对应 KeyUp 防粘连），随后通过 `SendInput` 发送 `Ctrl+V`。
  5. 若开启 `restore_clipboard`：等待约 `250ms` 让目标应用读完剪贴板，若剪贴板所有者仍为本进程/序号未变，则完整恢复快照并重新写入屏蔽标记防止还原内容进历史。

### 3.6 不抢焦点悬浮胶囊（`overlay`）
- Tauri 配置第二个窗口 `overlay`：无边框、透明背景、置顶、任务栏隐藏、默认不可点击穿透（`ignore_cursor_events = true`）。
- 在 Windows 初始化时设置 `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`，显示时用 `ShowWindow(hwnd, SW_SHOWNOACTIVATE)`，**确保呼出/隐藏胶囊绝不夺走当前聊天框、IDE 或浏览器的输入焦点**。
- 位置：默认主屏（或鼠标所在屏）底部居中偏上，自适应 DPI。
- 视觉：极简半透明深色圆角药丸，仅显示状态圆点/小波形 + 短文案（如“聆听中…”、“识别中…”、“整理中…”、“已取消”、错误信息 2.5 秒自动消失）。

---

## 4. 内置 4 套默认风格预设（均完全可改）

1. **`none`（不整理）**：直接输出 ASR 识别 + 本地热词/去尾标点后的原文，不请求 LLM。
2. **`light`（轻度整理）**：仅补全/修正标点、修正常见同音错别字、消除明显口吃重复；保留原句结构和个人口语表达，绝不总结或改写。
3. **`medium`（中度整理，设为默认风格）**：
   - 彻底清理纯语气词/停顿词（嗯、啊、呃、哎、对吧、是吧、OK、你知道吧等）、口头连接词铺垫（就是、这个、那个、然后呢、反正就是、说白了、就比如说→比如等）、句末模糊拖尾（啥的、什么的、之类的、句末呀/呗/哈/嘛/吧/哦）、口吃和相邻重复。
   - 处理自我修正（“A，不对，B”只留 B；保留“不是 A 而是 B”正常对比）。
   - **绝对保留**：全部实质信息/数字/专有名词/限制条件、问句语气与问号、承载态度的词（好的好的、没问题、可以可以、收到、谢谢）、原话顺序与语义块。
   - 按语义自然分段（超过 ~50 字且有多个语义块时分段）。
   - 硬性边界：只删不改，不脑补原文没有的原因或结论，不把口述压缩成书面摘要，只输出整理结果。
4. **`deep`（深度整理）**：整理为清晰、连贯、逻辑分明的书面表达，适合工作沟通与文档草稿；必要时按条目排版，但严禁编造原文不存在的事实或擅自回答问题。

---

## 5. 环境准备与验收标准

### 本机当前环境现状（实测）
- 已就绪：Windows（C 盘剩余 218GB）、Node `v26.13.0`、npm `11.20.0`、Git、winget、WebView2 Runtime `159.0.4402.55`、系统代理 `127.0.0.1:7890`。
- 缺失：Rust 工具链（`rustup`/`cargo`/`rustc`）与 Windows C++ 链接工具链（MSVC Build Tools + Windows SDK）。
- **工具链安装指引**：优先通过 `winget` 安装 VS 2022 Build Tools（含 `Microsoft.VisualStudio.Workload.VCTools`）及 `Rustlang.Rustup`（或官方 `rustup-init.exe`）。若受 UAC 限制无法无人值守安装 MSVC，请先检查是否可用 `winget` / `scoop` / 用户态工具链解决，实在受权限阻塞时明确报告具体阻塞步骤，同时确保所有代码结构完整无误。

### 交付验收标准（审核必查）
1. **代码与架构干净**：严格遵循第 1 节反膨胀红线，无死代码、无第三方闭源路径硬编码、无明文密钥落盘到仓库、日志对所有 API Key 脱敏。
2. **后端编译与测试全绿**：`cargo check`、`cargo test` 零错误零失败，至少覆盖：
   - 音频重采样（48kHz 双声道 → 16kHz 单声道 i16 PCM 长度与波形正确性）
   - DashScope `run-task`/`finish-task` JSON 协议构造、多种 `result-generated` 响应解析、结束超时兜底
   - 热词与正则替换、去尾句号边界（不误删问号/感叹号）
   - 短句跳过逻辑、风格 CRUD 与默认风格恢复、LLM 请求构造与降级逻辑
   - 配置加载/保存/密钥脱敏
3. **前端编译全绿**：`npm run build`（含 `tsc` 类型检查）零错误，双入口 `index.html` 与 `overlay.html` 产物正常生成。
4. **完整桌面应用可构建**：`cargo tauri build --debug`（或 `npm run tauri build -- --debug` / `cargo build`）可生成可运行的 `pure-voice.exe`。
5. **项目文档完整**：根目录提供 `LICENSE`（MIT）、`.gitignore`、简明中文 `README.md`（含快速开始与配置说明）。
