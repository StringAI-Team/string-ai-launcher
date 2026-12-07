# 服务端接口要求

本文描述当前客户端使用的公开集成边界。服务端实现不包含在此仓库中。
登录与目录接口是 Launcher 专用 API；一个仅支持模型推理的 OpenAI 兼容服务不能直接替代它。

## 登录与账户

| 方法与路径 | 用途 |
| --- | --- |
| POST /api/v1/launcher/auth/start | 创建 PKCE 授权请求，返回 auth_url、state、expires_at |
| POST /api/v1/launcher/auth/exchange | 用授权码和 verifier 交换登录令牌 |
| POST /api/v1/auth/refresh | 使用 refresh_token 刷新登录会话 |
| GET /api/v1/launcher/me | 账户摘要 |
| GET /api/v1/launcher/profile | 账户展示资料 |
| GET /api/v1/user/profile | 补充账户头像 |
| GET /api/v1/launcher/keys | 可选择的 Key 摘要 |
| POST /api/v1/launcher/api-key/ensure | 读取明确指定 key_id 的现有 Key，用于本地配置 |

start 请求包含 client_id、redirect_uri、code_challenge、code_challenge_method、device_id、platform、app_version。
当前 client_id 为 stringai-launcher，code_challenge_method 为 S256。系统浏览器访问 auth_url 后，
服务端完成用户登录与授权，重定向到本机 127.0.0.1 随机端口的 /auth/callback，携带 code 和 state。
客户端校验 state，再向 exchange 发送 code、state、code_verifier、redirect_uri、device_id。
服务端必须校验对应绑定、过期时间和授权码一次性使用。旧 deep link 仅用于兼容。

账户接口使用登录 Bearer Token。常见响应封装为：

```json
{"code":0,"data":{"keys":[{"id":1,"name":"Example","purpose":"api","status":"active","masked_key":"sk-...demo","is_hidden":false,"auto_managed":false}]}}
```

ensure 必须携带正整数 key_id；当前客户端绝不发送空请求体。服务端需检查归属、状态与可导入资格，
返回 api_key.id、secret、secret_returned 等字段；secret 只供 Rust 完成本次配置，不能由摘要接口返回。
用户界面不创建、轮换或撤销服务端 Key。普通的 purpose=api Key 可导入；内部专用 Key 不可导入。

## 工具与配置目录

| 路径 | 客户端所需内容 |
| --- | --- |
| GET /api/v1/launcher/tool-catalog | tools：工具 ID、状态、协议等能力摘要 |
| GET /api/v1/launcher/config-templates | provider 与各工具的声明式配置模板 |
| GET /api/v1/launcher/install-catalog | 按 platform、arch、region 查询安装动作目录 |

客户端只使用能力状态，不解释服务端路由策略。完整字段以 src-tauri/src/types.rs 为准。
目录不能赋予执行任意命令或任意下载地址的权限；原生适配器保留动作、来源、哈希和平台身份校验。
缺失或不可用能力必须明确返回错误，不能宣称配置成功。

## 模型与显式探测

模型请求使用用户选中的 API Key，不能使用启动器登录令牌。

- GET /v1/models：常规模型列表。
- GET /v1/models?client_version=0.158.0：Codex 结构化模型目录，解析见 tools/codex.rs。
- POST /v1/responses、/v1/chat/completions、/v1/messages：适配器按对应协议发送请求。

连接测试由用户显式触发，会产生真实推理请求。HTTP 200 不足以判定成功，必须收到有效的完整回复。
错误通过稳定错误码交给前端，不转发含密钥或完整模型正文的诊断数据。
退出启动器账户目前清理本地会话，不调用服务端撤销接口，也不撤销已配置的 API Key。
