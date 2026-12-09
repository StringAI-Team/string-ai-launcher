# String AI Launcher

String AI 桌面启动器：在一个窗口中检测、安装、配置和启动本机 AI 编码工具。

基于 Tauri v2、Rust、Vue 3 和 TypeScript。源码采用 [MIT](LICENSE) 许可。
默认发行配置连接 [String AI](https://www.string.ink/)，安装包入口为 [下载页](https://www.string.ink/download/)。

## 能力与边界

- 使用系统浏览器和 PKCE 登录，通过本机随机端口回调完成授权。
- 选择账户已有 API Key，预览配置差异，备份后写入客户端配置；不自动创建、轮换或撤销 Key。
- 同步所选 Key 的模型目录，可由用户显式发起连接测试。测试会发送真实推理请求，可能产生服务费用。
- 管理用户级 MCP、Skills、Prompts，支持启停、备份和 String 图片 MCP 配置。
- 提供中英文界面、系统/浅色/深色主题、配置引导与签名更新。

| 客户端 | 内部标识 | 当前能力 |
| --- | --- | --- |
| Codex CLI | `codex` | 检测、受管安装、模型配置、启动；直接卸载须确认受管所有权 |
| ChatGPT 桌面端 / Codex Desktop | `codex_desktop` | 检测、安装计划、共享 Codex 配置、打开/重启 |
| WorkBuddyCN | `workbuddy_cn` | 检测、配置合并、模型同步、打开；获取/卸载方式随平台而异 |
| Claude CLI | `claude_code` | 检测、使用已选普通 Key 配置 Anthropic Messages、显式测试连接、打开与启动；不依赖默认路由目录 |
| Claude Desktop | `claude_desktop` | 检测、打开、官方下载与配置指南；暂不支持模型 Key 自动配置 |

Codex CLI 与桌面端共用用户配置。安装、重启和配置修改均需用户操作；启动成功不等于客户端会话或协议验证成功。
Linux 保留源码支持，但本次迁移仅在 Windows 本地验证，不能据此承诺 Linux/macOS 安装包可用。

## 本地开发

需要 Node.js 22、npm、Rust 1.88+ 和对应平台的 Tauri v2 原生开发依赖。
Windows 使用 MSVC 工具链、C++ Build Tools 与 WebView2；macOS 使用 Xcode Command Line Tools；
Linux 需 WebKitGTK 4.1 等原生库。平台依赖见 [Tauri 前置要求](https://v2.tauri.app/start/prerequisites/)。
在本仓库根目录执行：

```sh
npm ci
npm --prefix frontend ci
npm run dev
```

```sh
cargo fmt --manifest-path src-tauri/Cargo.toml --check
npm run check
npm test
npm run test:scripts
npm run build:local
```

Windows 若默认是 GNU 工具链，可先在当前终端设置 `$env:RUSTUP_TOOLCHAIN='1.88.0-x86_64-pc-windows-msvc'`。
`build:local` 使用专门的覆盖配置，关闭更新产物签名和更新端点，无需官方更新私钥。
默认 `npm run build` 面向签名发行；它需要更新签名配置，不是无密钥构建入口。

## 目录

```text
frontend/       Vue 界面、i18n、IPC 类型和组件测试
src-tauri/      原生应用、客户端适配、凭据存储、配置事务和 Rust 测试
scripts/        版本同步、发行产物整理和脚本测试
docs/           公开开发与集成文档
```

## 数据与安全

完整令牌和 Key 不应进入渲染层。登录凭据在 macOS 使用 Keychain，在 Windows 使用当前用户 DPAPI，
Linux 使用目录 0700、文件 0600 的权限保护（不是加密）。配置导入会将 Key 写入第三方客户端需要的本地文件；
配置备份也可能包含凭据，不能上传到 Issue 或 Git 仓库。

本地状态位于 `~/.string-ai-launcher/`：偏好 `settings.json`、配置记录 `config-state.json`、
配置备份 `backups/`、资源备份 `resource-backups/`、禁用资源 `disabled-resources/`。
退出启动器账户不会撤销服务端 Key，也不会删除已写入第三方客户端的配置。

## 文档

- [架构与数据边界](docs/ARCHITECTURE.md)
- [服务端公开接口要求](docs/API.md)
- [自建服务适配与本地发行](docs/SELF_HOSTING.md)
- [贡献指南](CONTRIBUTING.md)
- [安全策略](SECURITY.md)
- [第三方声明](THIRD_PARTY_NOTICES.md)

本仓库不包含服务端实现。仅提供 OpenAI 兼容推理接口的服务不足以支持启动器登录与配置，
还需实现 Launcher 授权和目录接口。源码中的版本号不代表此次迁移发布了新的安装包。
