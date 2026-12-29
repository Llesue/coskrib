# PLAN — Writer 实时共享文档

## 目标与硬约束

- 交付一个**单 Rust 二进制**的实时共享文档 Web App：SQLite 本地存储、内嵌纯 JS 前端、Rust 直出 SEO 首屏，运行时不需要 Node。
- 前端**不使用 TypeScript**：Svelte 5 + Bits UI + Tailwind CSS v4 + Vite，源码全部为 `.js` / `.svelte`。
- 产品形态：Google Docs 式**同一篇文档多人同时编辑**（所见即所得），不是留言流 / 逐条提交。
- 格式与 Telegram 一致并增加标题：加粗、斜体、下划线、删除线、spoiler、行内代码、代码块、引用、链接、内联图片、H1–H3 标题；不支持列表、表格、原始 HTML。
- 权限：创建者即 Owner；Public / Private（4 位 PIN）；Lock 只允许已有成员（及 Owner）编辑；Owner 可删除整篇，也可直接编辑删除正文。
- 匿名身份：浏览器指纹 → `AnonNNNN`（数字随机、稳定）；输入时远程光标旁显示 Anon 名称，顶部显示「正在输入…」。

## 已确认的关键决策（与用户达成共识）

1. 单 Rust 二进制 + SQLite；Vite/Bun/Node 只存在于构建期。
2. 前端纯 JavaScript；推荐并采用 Svelte 5 + Bits UI（headless、可访问）+ Tailwind v4。
3. 协同：Yjs（浏览器）+ yrs（Rust 权威合并，启用 `small-client` 兼容 Yjs 13）；SQLite 持久化 Yjs 状态与 Markdown/纯文本快照。
4. 编辑器：ProseMirror + y-prosemirror，所见即所得；支持 Markdown 快捷输入、工具栏、快捷键与撤销/重做（按用户）。
5. 实时通道：WebSocket 为唯一可编辑通道；SSE 为只读实时流与 WebSocket 被阻断 / 断线时的自动降级，后台重连恢复后自动恢复编辑。
6. 图片：右键菜单 / 工具栏 / 粘贴 / 拖拽上传；统一方形缩略图（桌面 68×68、移动端 58×58，`object-fit: cover`）；点击灯箱放大；仅本文附件地址允许进入 Markdown/SEO。
7. SEO：公开文章由 Rust 直出标题、描述、canonical、OG/Twitter、JSON-LD 与正文 HTML，JS 加载后接管为实时编辑器；私密文章 `noindex, nofollow` 且不输出正文/摘要/OG；真实 404；`sitemap.xml` 只列公开且允许收录的文章；公开图片可无 Cookie 抓取，私密图片鉴权。公开默认可收录、Owner 可关。
8. Owner 删除 = 删除整篇文章（需输入 slug 确认）+ 可在正文中直接删除文字/图片；没有逐条删除。
9. Lock 语义：公开未锁 = 打开即成员可写；锁定 = 已有成员和 Owner 可写、新访客只读；私密 = PIN 进入，未锁时输入即成员，已锁时新输入只读；Owner 永远可写；解锁后已连接的只读访客自动升级。
10. 不做 `/explore` 公开目录（MVP），只靠 sitemap 与分享链接。
11. 标题 H1–H3：工具栏按钮、Markdown `#`/`##`/`###`、`Ctrl/⌘+Alt+1/2/3`（`0` 还原正文）；存在标题时宽屏右侧显示粘性大纲（自动 scroll-spy + 点击跳转）；SEO 首屏按 `h2/h3/h4` 语义输出。
12. 顶部交互：公开/锁定/下载/设置/删除集中进右上角「⋯」更多菜单；缩小后仍保留在线 chip、主题切换与新建。
13. 远端光标：Yjs awareness 增加 `{typing, idle}`；输入中标签全不透明，5 秒无输入变淡（`.42`），对方失焦时隐藏光标。
14. 版本号：根目录 `VERSION` 单一来源，贯穿前端、Rust 健康检查/SEO 页脚与 Android `versionName`；开发期固定 `0.0.1-beta.N`，正式发布需用户验收后去掉 beta。
15. Android 客户端：原生 Kotlin + Compose 外壳 + 系统 WebView，完整复用 Web 编辑器；首次启动配置服务器地址（预置默认地址，可修改）、原生底栏、图片选择上传、系统下载管理器、外部链接、错误重试、主题同步；同源导航限制与禁用文件访问。
16. 滚动条：全局细滚动条跟随主题；弹窗内部滚动条留出圆角边距，避免遮挡弹窗圆角。

## 数据模型（SQLite）

- `identities(id, fingerprint UNIQUE, anon_number UNIQUE, created_at, last_seen_at)`
- `articles(id, slug UNIQUE, owner_hash NULL, visibility, pin_hash, pin_version, locked, indexable, created_at, updated_at)`；迁移内置 `main`（无主、公开、可收录）
- `article_members(article_id, identity_id, joined_at)`
- `documents(article_id PK, state BLOB, content_md, content_text, updated_at)`
- `attachments(id PK, article_id, uploader_id, filename, mime, size_bytes, width, height, storage_key, created_at)`
- `app_settings(key, value)`（自动生成 `app_secret`，除非设置了 `APP_SECRET`）

## 认证与安全不变量

- Cookie：`wr_id` 身份、`wr_o_<articleId>` Owner 令牌哈希匹配、`wr_p_<articleId>` 私密访问令牌（HMAC-SHA256 绑定 article/user/pin_version/exp）。全部 `HttpOnly; SameSite=Lax; Path=/`（HTTPS 加 `Secure`）。
- PIN：4 位数字，Argon2 哈希；错误按 (article, IP) 限流 5 次 → 锁 10 分钟；仅在 `TRUST_PROXY=true` 时采信转发头。
- 服务端在 WebSocket 握手时计算 `can_edit`；只读连接的 `update`/`snapshot` 被拒绝；修改 PIN 或转私密时 `revoke_non_owners()` 发送 `access_revoked` 并关闭连接、清理 awareness。
- 客户端不能提交 HTML 进入 SEO：快照 Markdown 由 `src/markdown.rs` 严格转义渲染；图片只允许 `/api/articles/<slug>/attachments/<id>`；链接只允许 http/https/mailto。
- 所有请求路径的 SQLite 操作通过 `spawn_blocking` + 进程内单连接串行执行；yrs 合并/编码在 `spawn_blocking` 中执行。

## 实时协议

- WS `/api/articles/:slug/ws`：服务端首帧 `sync_state`（完整 Yjs update v1，base64）+ 缓存 awareness；客户端回发自己完整状态合并；之后增量 `update`、`awareness`、`snapshot`。服务端广播 `doc_update`、`awareness`、`awareness_remove`、`presence`、`article_updated`、`access_revoked`、`article_deleted`、`error`。
- SSE `/api/articles/:slug/events`：建立时发送 `sync_state` + 缓存 awareness + presence，随后推送同样的广播事件；不接收客户端消息。
- 客户端 `CollabProvider`：WS 打开后等待 `sync_state` 才进入可编辑；WS 断开或 2.2s 未连上自动打开 SSE 进入只读降级（后台按 1s→5s 退避重连 WS）；WS 恢复后关闭 SSE 并切回可编辑。权限变化（如锁定被解除后访客自动加入）通过 `setCanEdit` 触发重连以重新握手。
- 快照：本地编辑（非 `REMOTE_ORIGIN`）触发 420ms 防抖，调用 ProseMirror → Markdown/纯文本序列化，经 WS `snapshot` 写入 `documents`。

## 已完成（验收状态）

- [x] Rust 后端：身份、文章/设置、PIN 解锁与限流、锁定成员语义、Owner 认领、上传/媒体/导出、WS/SSE 实时服务、yrs 合并与防抖持久化、附件清理。
- [x] Rust SEO：Markdown→HTML 渲染器（10 个单元测试，含标题 `h2/h3/h4` 与转义）、公开首屏、私密门、404、robots、sitemap、indexable 开关、og:image、JSON-LD、数据/脚本安全头与 CSP、版本页脚。
- [x] 集成测试 `tests/api.rs`：8 个测试（真实 TCP + WebSocket/SSE + SQLite 持久化校验），全部通过。
- [x] 前端纯 JS：Svelte 5 + Bits UI + Tailwind v4 + ProseMirror + Yjs 全部页面与组件；`oxlint` 0 warning、构建 0 warning；`bun test tests` 10 个序列化/纯文本测试通过。
- [x] 标题与大纲：H1–H3 节点、输入规则、快捷键、工具栏按钮、右侧粘性大纲（scroll-spy + 点击跳转）、Markdown/SEO 语义渲染。
- [x] 顶部菜单整合与细节修正：公开/锁定/下载/设置/删除收进「⋯」菜单；Writer 图标与 URL 标题对齐；统一 68px 方形缩略图；全局与弹窗细滚动条；远端 Anon 标签 5 秒淡出、失焦隐藏；版本号 `v0.0.1-beta.1` 全站可见。
- [x] Playwright E2E（`scripts/e2e.mjs`）：117 个断言通过、0 console error / pageerror，覆盖并发合并、光标/正在输入/5 秒淡出/失焦隐藏、标题与大纲、header 对齐、格式快捷输入、工具栏/撤销重做、右键菜单、方形缩略图/灯箱、「⋯」菜单下载/锁定/设置、弹窗滚动条与圆角、版本号、SEO 无 JS、锁定/解锁升级、私密 PIN/错误 PIN/轮换/转公开、SSE 降级与恢复、深色/移动端、删除流程。
- [x] Android 客户端：`android/` Kotlin + Compose 外壳；首次启动服务器设置、原生底栏、图片选择、系统下载（携带 Cookie）、外链、错误页/重试、主题同步；Release APK 已签名（`versionName=0.0.1-beta.1`）。
- [x] 视觉 QA：桌面浅/深、设置弹窗、右键菜单、图片编辑、灯箱、新建页、PIN 门、只读锁定、SEO 无 JS、移动端浅/深截图检查并修正（弹窗动画等待截图；右键菜单定位；移动端 header 单行、工具栏图片按钮固定可见；header 对齐与弹窗圆角）。
- [x] Release 构建与文档（README、PLAN、.gitignore、VERSION）。

## 后续可做（不在本次范围）

- 生成真正的缩略图（服务端 WebP）、版本历史/回滚、Owner 恢复密钥与多设备管理、`/explore` 公开目录、代码块语法高亮、多实例部署（外置房间总线/对象存储）、PIN 门对文章公开化/删除的实时感知、更细的成员管理（列出/移除成员）、Android 离线缓存/原生编辑器（当前为 WebView 外壳）、正式签名密钥托管与 Play 发布流程。
