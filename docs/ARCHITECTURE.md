# 启动器架构

## 调用关系

```text
Vue 界面 -> bridge.ts -> Tauri commands -> Rust 服务与客户端适配器
                                      -> Launcher HTTPS 接口
                                      -> 用户级配置、系统凭据库与受管安装器
第三方 AI 客户端 -> 所选 Key 对应的推理服务
```

渲染层负责展示、用户确认和进度。Rust 主进程负责凭据、网络调用、路径校验与文件修改。
服务端能力目录决定工具是否可配置；本地注册表决定本机是否具备对应检测、安装或启动实现。
服务可用性、本机安装状态与实际连接成功是独立状态。Codex、WorkBuddyCN 与 Claude CLI 使用用户所选普通 Key；默认 Launcher composite 路由目录不作为这些已实现配置适配器的准入条件。Claude CLI 连接能力通过 Anthropic Messages 显式测试和网关权限判定，Claude Desktop 仍由服务端目录保持未开放。

| 模块 | 职责 |
| --- | --- |
| src-tauri/src/lib.rs | 应用生命周期、Tauri commands 与事件 |
| api_client.rs / auth.rs / callback.rs | HTTP、登录会话、PKCE、本机回调 |
| credstore.rs / settings.rs | 凭据存储、非敏感偏好与原子写入 |
| types.rs / key_selection.rs | 公开数据投影、Key 导入校验 |
| tools/mod.rs / codex.rs / claude.rs | 客户端注册、配置适配与模型目录同步 |
| tools/managed.rs | 配置快照、锁、外部修改检测、备份与恢复 |
| tools/process.rs / installer.rs | 本机进程、安装计划、平台包验证与受管卸载 |
| resources.rs / resources/ | 用户级资源扫描、显示、启停与备份 |
| connection.rs / updates.rs | 显式模型探测与应用更新 |
| frontend/src/bridge.ts | 脱敏的 IPC 类型与命令封装 |

## 数据边界

接口反序列化仅保留启动器需要的字段，账户与 Key 的额外服务端元数据不进入渲染层。
资源列表的 groupId 只是把同一 MCP 在多个本机客户端中的定义合并显示，不是服务端账户路由信息。

完整 Key 通过原生进程请求并写入所选客户端，不返回 Vue。Key 校验保留 active、所有者由服务端确认、
禁止内部专用凭据等约束。客户端不推断实际协议权限，显式模型测试由服务端裁决。

Codex 的配置、凭据和模型目录在受管配置流程中一起更新。恢复操作需要检查外部修改；
不要绕过 managed 模块直接覆盖用户文件。资源备份是独立路径，恢复模型配置不能抹去后续资源修改。

## 本地状态

数据根目录为用户主目录下 .string-ai-launcher。settings.json 保存偏好，config-state.json 保存配置状态，
backups 保存客户端配置基线，resource-backups 保存资源备份，disabled-resources 保存被显式禁用的资源。
Windows/Linux 的登录凭据位于 credentials，macOS 使用 Keychain。
日志目录由 tauri-plugin-log 按平台解析，应在收集前脱敏。

配置原子替换不能保证第三方客户端立刻重新加载配置。打开或重启需要显式用户操作，避免影响未保存的工作。
