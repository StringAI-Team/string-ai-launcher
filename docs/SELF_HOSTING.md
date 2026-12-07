# 自建服务适配与本地发行

## 默认连接

默认构建连接 www.string.ink，图片 MCP 使用 mcp.string.ink，应用更新与工具镜像使用 updates.string.ink。
这些是公开服务入口。独立源码不包含服务端部署、账号配置或运维资料。
当前没有运行时任意网关切换功能，Fork 适配需要修改源码和服务端配置后重新构建。

先确认自建服务实现了 [Launcher 接口要求](API.md)。仅替换一个推理 base URL 无法完成登录。

| 位置 | 需要同步检查的配置 |
| --- | --- |
| src-tauri/src/settings.rs | DEFAULT_BASE_URL、normalize_base_url 以及 load 对已有偏好的规范化 |
| src-tauri/src/api_client.rs | normalize_launcher_auth_url 的主机、路径、redirect/state 校验与登录地址 |
| src-tauri/src/lib.rs | Key 管理网页地址 |
| src-tauri/src/auth.rs | CLIENT_ID、SCHEME、LEGACY_REDIRECT_URI |
| src-tauri/src/resources/catalog.rs、mutations.rs | MCP 端点、服务地址匹配和资源来源识别 |
| src-tauri/src/tools/installer.rs | 镜像目录及下载来源 allowlist；保持精确哈希、大小和平台身份校验 |
| frontend/src/avatar.ts、登录/账户/主站弹窗组件、i18n | 头像相对地址、展示域名和双语文案 |
| src-tauri/tauri.conf.json | 应用 identifier、deep link、updater 公钥与端点 |
| src-tauri/src/credstore.rs、settings.rs、resources 与安装适配器 | Keychain 服务名及本地状态命名空间，防止与官方安装相互覆盖 |

这是改造检查表，不是已实现的环境变量开关。修改域名后仍应拒绝非预期主机、携带凭据的 URL 和错误回调。
不要通过删除校验或允许任意下载地址来完成适配。公开例子请使用 example.invalid 或 localhost 测试服务。

## 不需要更新密钥的本地构建

```sh
npm ci
npm --prefix frontend ci
npm run build:local
```

该命令加载 src-tauri/tauri.local.conf.json，同时设置 createUpdaterArtifacts=false 和 updater.endpoints=[]。
仅关闭更新产物签名并不会关闭客户端更新检查，所以两个设置需一起覆盖。
若仅验证编译、不生成安装器，可执行：

```sh
npm run build:local -- --debug --no-bundle
```

macOS 无正式开发者证书时可在当前构建进程设置 APPLE_SIGNING_IDENTITY=-。
这不等于 Developer ID 签名或公证；Windows 本地包也不因此获得 Authenticode 签名。

## 自有签名发行

保留官方 updater 公钥只适用于验证官方包。Fork 应生成自己的密钥，替换公钥与 HTTPS 更新端点，
并使用独立应用标识和本地目录，防止拉到不适合自身配置的官方更新。
私钥仅置于受保护的本地签名环境，不提交、不放入文档。
Tauri 签名参数参考 [官方更新文档](https://v2.tauri.app/plugin/updater/)。

使用 npm run release:version -- 0.2.1 同步版本。运行检查和测试后，在各目标平台完成构建与签名。
prepare-release 脚本是产物整理器，不运行构建、测试、代码签名或签名真实性验证。
它要求输入包含三个平台目录：macos-aarch64、macos-x86_64、windows-x86_64。
前两者包含 .dmg、.app.tar.gz 及同名 .sig，Windows 包含 -setup.exe 及同名 .sig。

在已有 tmp 目录下创建全新的输出目录，例如：

```sh
npm run release:prepare -- --source=artifacts --output=tmp/release-0.2.1 --version=0.2.1 --channel=staging --baseUrl=https://downloads.example.invalid
```

将示例域名替换为自己的公开 HTTPS 下载源。输出目录必须尚不存在，父目录必须存在；脚本不会删除旧输出。
它整理三个 updater 平台条目、下载文件、SHA256SUMS.txt 与 latest.json。
所有平台包均验证后再发布更新清单；不要将安装包和签名私钥提交到源码仓库。
