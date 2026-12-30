# PLAN — Coskrib（Writer）实时共享文档

> 反馈阶段已结束，范围冻结。除用户明确提出的需求外不再主动加功能；优先把已有体验、安全和原生端做扎实，避免变成庞然大物。
> 品牌名已确定为 **Coskrib**，现有部署/仓库暂用 Writer 命名，改名列入 M1。

## 目标与硬约束

- 交付一个**单 Rust 二进制**的实时共享文档服务：SQLite 本地存储、内嵌纯 JS 前端、Rust 直出 SEO 首屏，运行时不需要 Node。
- 前端**不使用 TypeScript**：Svelte 5 + Bits UI + Tailwind CSS v4 + Vite，源码全部为 `.js` / `.svelte`。
- 产品形态：Google Docs 式**同一篇文档多人同时编辑**（所见即所得），不是留言流 / 逐条提交。
- 格式：加粗、斜体、下划线、删除线、spoiler、行内代码、代码块、引用、链接、内联图片、H1–H3 标题、分割线；不支持列表、表格、原始 HTML。
- 权限：创建者即 Owner；Public / Private（默认 4 位数字 PIN，可升级为 6–10 位字母数字密码）；Lock 只允许已有成员（及 Owner）编辑；Owner 可删除整篇，也可直接编辑删除正文。
- 匿名身份：浏览器指纹 → `AnonNNNN`（数字随机、稳定）；可选自定义昵称与头像，可随时切回 `AnonNNNN`。
- 正式版发布前版本保持 `0.0.1-beta.N`；根目录 `VERSION` 为单一来源，贯穿前端、Rust 健康检查/SEO 页脚与 Android `versionName`。

## 范围冻结（已确认要做）

### A. Web / 编辑器体验
- header：logo 与 URL/文章名垂直居中对齐；状态小字（`COSKRIB · OWNER/共享文档 · 公开/私密/已锁定`）按用户要求移到编辑卡片底部状态栏中间（保存状态与字数之间）。
- 长域名/长文章名：域名要么完整显示、要么整个隐藏（不做半截省略），只保留 `/slug`；`/slug` 本身放不下才截断；悬停可看完整地址。
- 版本号从卡片 footer 右侧移到卡片下方居中区域，并和「隐私说明」链接放在一起；其他页面页脚同步。
- 右键菜单加入红框里的格式操作（加粗、斜体、下划线、删除线、剧透、行内代码、代码块、引用），跟随当前选区状态。
- 修复输入 `# ` / `## ` / `### ` 转换标题时光标落到标题外（下一行）的 bug。
- 剧透：默认隐藏，点击才显示；鼠标移开 5 秒后重新覆盖；再次点击可切换。
- 删除线线条颜色改为红色。
- 支持分割线：输入 `----`（及 `---` / `***`）转为水平线，Markdown / SEO 输出 `<hr>`。
- 深色主题拉开编辑卡片与页面背景的明度差。
- 隐私说明页 `/privacy`（Rust SSR 可直接访问），说明收集的数据、Cookie、IP 用途、图片处理、存储/备份、联系方式占位；入口放在卡片下方、设置与 Android 关于页。
- 新增：链接 `Ctrl/⌘+点击` 打开、右键链接操作；Slash 命令与选区浮动工具条；Markdown 粘贴/导入；复制为富文本/Markdown；恢复上次阅读/光标位置；专注写作模式；移动端大纲抽屉；Web 端「我的文章」；纯匿名访问统计；PWA 支持；中/英界面切换与文章语言标记；标题锚点分享；OG 分享封面图。
- 长文档搜索（文档内查找）、ZIP（md + 图片）导出、HTML/PDF 导出。
- 远端光标显示选区范围，点击在线头像跳到对方位置；可选昵称 + 头像。

### B. 图片与隐私 / 安全
- 行内缩略图再缩小（很小很小的方形缩略图，桌面/移动端约 32–36px），点击灯箱查看也加载服务端生成的压缩预览图（WebP）；原图只在「下载原图」时提供。
- 服务端生成缩略图/预览图，上传与下载时去除 EXIF/GPS 等元数据。
- Web 端不暴露真实文件名：接口、Content-Disposition、灯箱下载属性、JSON 都用随机附件 ID 或通用名。
- 图片防盗链：阻止第三方站点外链当图床；同时保证本站灯箱/下载、SEO 抓取和 `og:image` 正常。
- 隐私说明页（见 A）。
- 公网安全加固：状态变更接口与 WS/SSE 的 Origin 校验；按 IP/身份限流与配额（文章创建、上传数量/容量、WS 消息速率、文档总大小、连接数）；HTTPS 部署提示与 HSTS 由反代负责。
- 管理员配置 `ADMIN_TOKEN` 环境变量；未配置时 `/admin` 不开放；登录后换取短期 HttpOnly + SameSite=Strict 会话；登录限流、不记录密钥。
- 站点管理员后台：更详细的全站日志（解锁失败、IP 摘要、限流、上传/存储占用、系统事件、审计），全站设置（站点名称、默认服务器地址、配额/阈值、密码策略阈值、隐私页联系信息、备份状态等）；日志脱敏/分页/保留期限。
- 文章 Owner 日志：本人文章的解锁失败/异常尝试、成员加入/移除、设置变更、上传/删除、快照恢复等，不含正文。
- PIN 策略：默认 4 位数字；跨 IP 失败达到阈值时非 Owner 进入全局退避，并提示 Owner 升级为 6–10 位字母数字混合密码（也可主动升级）；`pin_version` 递增使旧令牌/连接失效。
- 会话与设备管理：查看已登录设备/会话并撤销；私密文章已解锁访客可移除。
- 编辑权限申请：只读访客申请编辑，Owner 批准/拒绝。
- 成员管理/滥用防护：Owner 可移除成员；按文章/身份/IP 限制上传与编辑。

### C. 数据、历史与运维
- 历史快照与回滚：定时/按版本保存 Yjs 快照，Owner 可恢复误删内容；历史版本 diff 对比；操作时间线（谁在何时加入、编辑、删除、改名/设置变更）。
- 回收站/软删除：删除的文章保留 30 天，Owner 或管理员可恢复。
- Owner 恢复：恢复码 + Web 端生成二维码，Android 扫码配对添加服务器并继承 Owner/成员身份；多设备 Owner。
- 自托管增强：Dockerfile + docker-compose、`backup` / `restore` 命令、GitHub Actions 构建多架构二进制与 Release 包；定时加密备份与恢复演练。
- API 版本化：`/api/v1` 稳定契约 + OpenAPI 文档 + 错误码说明；设备令牌鉴权。
- 站点白标：站点名称/Logo/主题色/页脚/默认语言可由管理员配置，Android 客户端启动时同步。
- 无障碍与高对比度：键盘完整操作、屏幕阅读器标签、焦点环、高对比主题、TalkBack。
- 性能回归基准：长文档（1 万字 + 100 图）、20 并发光标、连续上传、内存/磁盘/连接上限自动化测试。

### D. Android 客户端（用户确认：Kotlin + Compose 原生外壳 + 系统 WebView）
> 2026-12-30 变更：用户验收纯原生 Compose 版后认为界面太丑、存在两套 UI 与“整篇覆盖导致 Web 刷新”的割裂，讨论 Tauri/WebView 后确认采用 **Compose 原生外壳 + 系统 WebView 加载 Web 版**，放弃纯原生编辑器主线（旧原生代码已删除）。
- Kotlin + Jetpack Compose 原生外壳，加载已加入服务器的 Web 页面；界面、编辑器、评论、历史、分享、设置、管理后台与 Web 100% 一致，实时协作直接复用 ProseMirror + Yjs + WebSocket（增量合并，不刷新）。
- 底栏只保留「主页 / 我的 / 设置」，去掉后退与刷新；系统返回先走 Web 历史，再回 `/main`，最后退出；底栏选中态与 Web 路由同步（主页 ↔ `/me`）。
- 首次启动配置服务器（只信任系统 CA、HTTP 明文提示风险）；多服务器添加/切换/重命名/移除；WebView Cookie 存储与清除。
- 快速加入/打开：输入链接或 slug 打开任意服务器文章；扫描 Web 端生成的 Owner 配对二维码（系统相机拍照 + ZXing 解码）并继承 Owner/成员身份。
- 系统集成：**用 Coskrib 打开** `ACTION_SEND` 分享入口、`writer://` 自定义协议、App Links 占位 + `assetlinks.json`、长按图标快捷「新建文章 / 最近文章」。
- 文件与下载：图片选择（相册/文档）、Markdown 导入文件选择、系统 DownloadManager 下载（带登录 Cookie 与文件名推导）、外链跳转系统浏览器。
- 主题与系统栏：Web 深/浅主题切换实时同步状态栏/导航栏图标与外壳配色；edge-to-edge 安全区适配（状态栏/手势条不遮挡内容），保留 WebView `adjustResize` 键盘基线。
- 扫码配对/添加服务器；平板/折叠屏直接使用 Web 响应式布局。
- 安全：关闭 WebView 远程调试、无自定义 TrustManager、`allowFileAccess=false`、混合内容禁止、同源外导航外部打开；Release 开启 R8/资源裁剪。
- 已知边界：离线页面、键盘/输入法动画由系统 WebView 决定；未实现原生 Yjs 离线 CRDT。
- 首版仍是 `0.0.1-beta.N` 签名 APK；正式发布需用户验收。

### E. 明确不做（拒绝或暂缓）
- ~~slug 改名~~（文章地址创建后固定）；独立显示标题暂缓。
- ~~模板库~~
- ~~评论 `@` 与通知中心~~
- ~~Android 桌面小组件~~（长按图标快捷方式保留）
- ~~Android 禁截屏 / PIN/指纹应用锁~~（Web 做不到，Android 也不做）
- ~~`/explore` 公开目录~~、列表/表格/原始 HTML、代码块语法高亮、多实例水平扩展（维持单二进制 + SQLite）。

## 数据模型（当前 + 计划扩展）

- 已存在：
  - `identities(id, fingerprint UNIQUE, anon_number UNIQUE, created_at, last_seen_at)`
  - `articles(id, slug UNIQUE, owner_hash NULL, visibility, pin_hash, pin_version, locked, indexable, created_at, updated_at)`；迁移内置 `main`
  - `article_members(article_id, identity_id, joined_at)`
  - `documents(article_id PK, state BLOB, content_md, content_text, updated_at)`
  - `attachments(id PK, article_id, uploader_id, filename, mime, size_bytes, width, height, storage_key, created_at)`
  - `app_settings(key, value)`（自动生成 `app_secret`，除非设置了 `APP_SECRET`）
- 计划新增：附件缩略图/预览图存储、历史快照表、回收站/软删除字段、成员最后打开时间、访问统计、操作/安全事件日志、设备会话/配对令牌、文章权限申请、自定义昵称/头像、站点设置（或继续放 `app_settings`）。

## 认证与安全不变量

- Cookie：`wr_id` 身份、`wr_o_<articleId>` Owner 令牌哈希匹配、`wr_p_<articleId>` 私密访问令牌（HMAC-SHA256 绑定 article/user/pin_version/exp）。全部 `HttpOnly; SameSite=Lax; Path=/`（HTTPS 加 `Secure`）；管理员会话 `HttpOnly; SameSite=Strict`。
- PIN / 密码：Argon2 哈希；默认 4 位数字；升级后 6–10 位字母数字；错误按 (article, IP) 限流 5 次 → 锁 10 分钟，并新增按文章的跨 IP 尝试计数与退避；仅在 `TRUST_PROXY=true` 时采信转发头。
- 服务端在 WebSocket 握手时计算 `can_edit`；只读连接的 `update`/`snapshot` 被拒绝；修改 PIN 或转私密时 `revoke_non_owners()` 发送 `access_revoked` 并关闭连接、清理 awareness。
- 状态变更 HTTP 接口与 WS/SSE 校验同源 `Origin`/`Referer`（原生 App 通过白名单/设备令牌）。
- 客户端不能提交 HTML 进入 SEO：快照 Markdown 由 `src/markdown.rs` 严格转义渲染；图片只允许 `/api/articles/<slug>/attachments/<id>`；链接只允许 http/https/mailto。
- 上传只接受 PNG/JPEG/GIF/WebP 魔数 + 尺寸/像素上限；文件名脱敏、存储随机 ID、禁 SVG；私有附件鉴权；公开图片防盗链且保留 SEO 抓取能力。
- 所有请求路径的 SQLite 操作通过 `spawn_blocking` + 进程内单连接串行执行；yrs 合并/编码在 `spawn_blocking` 中执行。
- 日志脱敏：不记录 Cookie、密码/PIN、访问令牌、正文、真实文件名或分享票据。

## 实时协议

- WS `/api/articles/:slug/ws`：服务端首帧 `sync_state`（完整 Yjs update v1，base64）+ 缓存 awareness；客户端回发自己完整状态合并；之后增量 `update`、`awareness`、`snapshot`。服务端广播 `doc_update`、`awareness`、`awareness_remove`、`presence`、`article_updated`、`access_revoked`、`article_deleted`、`error`。
- SSE `/api/articles/:slug/events`：建立时发送 `sync_state` + 缓存 awareness + presence，随后推送同样的广播事件；不接收客户端消息。
- 客户端 `CollabProvider`：WS 打开后等待 `sync_state` 才进入可编辑；WS 断开或 2.2s 未连上自动打开 SSE 进入只读降级（后台按 1s→5s 退避重连 WS）；WS 恢复后关闭 SSE 并切回可编辑。
- 快照：本地编辑（非 `REMOTE_ORIGIN`）触发 420ms 防抖，经 WS `snapshot` 写入。
- 撤销/重做：y-prosemirror `yUndoPlugin` / Yjs `UndoManager`，只追踪本地客户端事务；撤销不会删除远端并发插入的字符。

## 阶段计划（按优先级实施）

- **M1 体验与安全基础**：品牌改名 Coskrib；header/缩略/版本页脚/隐私页；右键格式菜单；`# ` 光标 bug；剧透点击 + 5 秒；删除线红色；分割线；深色对比度；链接交互/浮动工具条/Slash；文档内搜索；移动端大纲；恢复位置。
- **M2 图片与安全加固**：缩略图/预览图生成；EXIF 清理；隐藏真实文件名；防盗链；Origin 校验；限流与配额；PIN 升级提示与跨 IP 退避；Owner 日志；`ADMIN_TOKEN` 后台与全站设置；隐私页收尾。
- **M3 数据与协作能力**：可选昵称/头像；成员/权限申请；只读/评论分享角色；历史快照回滚 + diff + 操作时间线；回收站；Owner 恢复/扫码配对/会话设备管理；我的文章/收藏/搜索/活动摘要；标题锚点；ZIP/HTML/PDF 导出；OG 封面；访问统计。
- **M4 自托管与质量**：Docker/备份恢复命令/CI 多架构、API `/api/v1` + OpenAPI、白标、中英切换、PWA、离线编辑、无障碍、性能回归测试。
- **M5 Android 客户端**：先尝试了完全原生 Compose 重写（已废弃并删除代码）；用户确认后改为 **Kotlin + Compose 原生外壳 + 系统 WebView**，共享 Web 界面与 Yjs WebSocket 协作。

## 当前进度

- [x] M1 批次 1（已验证）：header 布局/长域名整段隐藏、`# ` 标题光标、剧透点击+5秒、删除线红色、分割线、右键格式菜单、版本/隐私页、深色对比度、32px 缩略图。
- [x] M1 批次 2（已验证，E2E 132 断言 / 0 console error，Rust 11 单测 + 8 集成测试，前端 11 单测）：品牌改名 Coskrib、链接交互（Ctrl/⌘ 点击 + 右键打开/编辑/移除）、专注模式、文档内搜索、移动端大纲抽屉、恢复上次位置、复制为 Markdown/富文本、Markdown 粘贴与导入、Slash 命令、选区浮动工具条。
- [x] M2 图片与安全：WebP 缩略图/灯箱预览、去 EXIF、隐藏真实文件名、防盗链；Origin 校验；PIN 6–10 位字母数字升级、跨 IP 退避与 Owner 提示；Owner/全站审计日志；ADMIN_TOKEN 后台与站点设置。剩余：细粒度限流配额阈值面板化。
- [x] M3 数据与协作：回收站/软删除、昵称头像、我的文章/收藏/置顶/活动、成员移除与封禁、编辑申请、Owner 恢复码/配对/多设备、只读/评论分享与评论、历史快照/diff/回滚/时间线、ZIP/HTML/PDF 导出、标题锚点、访问统计、动态 OG SVG。
- [x] M4 完成部分：Docker/Compose、备份恢复脚本、CI/Release/Android workflows、自托管文档、性能回归脚本、PWA manifest/图标/Service Worker、高对比度、白标主题/品牌 API、`/api/v1` 别名、OpenAPI 文档、设备令牌、客户端完整中/英 i18n（语言切换即时生效并同步标题/aria/日期）。剩余：Web 离线编辑合并、服务端 SEO 首屏英文、更细的无障碍走查。
- [x] M5 Android 客户端（WebView 外壳，最终方案）：Kotlin + Compose + 系统 WebView；多服务器、底栏主页/我的/设置、SPA 路由与返回同步、主题/edge-to-edge 同步、图片与 Markdown 文件选择、下载、外链、深链/分享/快捷方式、输入链接或 slug、系统相机扫描配对二维码；R8 压缩后 APK 约 2.3 MB。旧纯原生 Compose 代码已删除。
- [x] 体验修复（用户真机反馈）：Web 端 `/me` 被 ambient 背景遮挡导致空白；刷新/重载时本地空段落合并进 Yjs 文档导致顶部每次多空行；选区浮动工具条动画覆盖定位 transform 导致挡住选中文字；移动端顶部操作按钮溢出裁切；状态小字移到编辑卡片底部状态栏中间。
- [x] 第二轮反馈全部完成（E2E 164 断言）：手机端键盘上方紧凑格式栏；所有端隐藏红框 Markdown 工具 UI 入口（快捷输入/快捷键/渲染导出保留）；`/` 菜单内滚轮不消失；大纲按钮移入顶部操作区并修复点击被关闭；Header 与编辑卡片同宽、大纲出现自适应；更多菜单精简 + 下载二级菜单 + 复制链接顶部按钮；我的文章改名个人设置；完整中英文 i18n（591 条字典）；评论数量仅打开后显示；评论卡片去掉已解决并把删除移到右上角；所有文字头像统一 NN 圆形；状态/隐私/版本号 footer 一体居中；图片后光标留净空；灯箱滚轮/双指捏合缩放（以鼠标/双指中点为中心）+ 拖动平移；手机 Header 滚动吸顶紧凑；大纲显示阈值 1240→960px。
- [x] 第三轮反馈全部完成（E2E 173 断言）：Header 贯穿编辑区+大纲、大纲不顶头与卡片顶对齐；footer 去掉角色段与右键上传提示；`/me` 智能返回上一页；右键菜单去掉多余“右键”提示；Android 设置主题跟随系统/浅色/深色；手机 Header 停靠使用迟滞阈值消除抽搐；手机专注模式退出按钮不再压住编辑区；Android 图标更新为 Coskrib 新标；界面语言随浏览器语言自动选择（手动可覆盖）；Android WebView PDF 打印接入原生 PrintManager（导出页外部脚本适配 CSP）；Android 多服务器 Cookie 加密快照隔离；320px 极窄屏压缩 Header 修复；英文手机 Header 单行；API 错误码/导出页/后台日志事件本地化；BareHeader/管理后台增加语言切换；Android 服务器默认名保留端口并迁移旧重名；下载二级菜单改为手风琴避免移动端子菜单裁切。
- [x] 手机端信息架构精简（E2E 181 断言）：底栏「主页」改名「文稿」并新增 `/library` 文稿列表页（当前服务器、搜索、新建、更多里的打开链接/回收站/动态/隐私）；手机宽度下文章页顶栏只保留返回 + `/slug` + `⋯`（评论/大纲/复制链接/主题/新建/隐私等收进更多菜单），顶部格式工具栏移除（仅键盘上方出现），在线状态只留小头像，footer 只留保存状态；「我的」仅展示当前服务器资料（头像/昵称编辑展开/Anon/加入·Owner·收藏统计 + Owner 恢复二级面板），不再放文章列表/回收站/动态/主题语言切换；Android 设置改为 5 行分组（外观/服务器/加入与配对/数据与隐私/关于）+ 二级页；桌面 Web 保持原完整布局。额外修复：手机下载二级菜单改为菜单内展开避免屏外裁切；Android 清除 Cookie 时同时清除 Cookie 快照。
- [x] 第四轮反馈全部完成（E2E 200 断言）：手机文章页 header 顶部完全透明、仅吸顶时显示横向满宽毛玻璃背景与细分隔线；Android 底栏背景延伸到屏幕下边缘（按钮仍在手势条上方）；远端光标 `AnonNNNN` 标签移动 300ms 动画（首次直接出现、消失清理、尊重 reduced-motion）；手机文章页有评论时显示评论徽标，新评论实时广播并播放小动画（自己评论/删除不播放）；加载界面与内容交叉淡入淡出；修复「设置 → 文稿」错误显示「我的」及系统返回优先关闭页面内状态；下载改为桌面浮动二级菜单 / 手机独立二级面板（碰撞检测翻转、返回逐层关闭）；Owner 独立「成员管理」入口（待处理申请角标、成员搜索与 NN 头像、移除二次确认、已移除/封禁列表与解除封禁接口）；文稿页搜索框改为「文稿地址」打开器（支持 `test` / `/test` / 当前服务器完整链接，移除更多菜单重复入口），用户文案统一「文稿地址」；弹窗滚动内容移入内层裁切修复右上/右下滚动条小三角；应用 Logo 由字母 C 改为「Co」（Web/图标/Android），Android 自适应图标与快捷方式按 Web 图标同比例对齐。
- [x] 管理后台补齐（E2E 212 断言）：`/admin` 重新做成六栏管理台（概览 / 文稿管理 / 回收站 / 身份 / 日志 / 全站设置）；新增 `GET /api/admin/articles`（搜索/状态/分页）、`DELETE /api/admin/articles/{slug}`（确认后软删除）、`GET /api/admin/identities`（搜索/使用统计）；`GET /api/admin/logs` 增加关键字/严重级别筛选、分页与事件列表；全站设置按品牌外观/语言隐私分组并加前后端校验；概览补充评论/成员/分享/快照统计；回收站复用恢复接口；修复管理后台头部漏改的旧小写 c 标识。
- [ ] 待补充说明：Web 端离线编辑合并仍为已知缺口；服务端 Rust 直出 SEO/404/隐私首屏仍以中文为主（SPA 接管后按所选语言显示）。

## 已完成基线（仓库初始版本）

- [x] Rust 后端：身份、文章/设置、PIN 解锁与限流、锁定成员语义、Owner 认领、上传/媒体/导出、WS/SSE 实时服务、yrs 合并与防抖持久化、附件清理。
- [x] Rust SEO：Markdown→HTML 渲染器（10 个单测）、公开首屏、私密门、404、robots、sitemap、indexable 开关、og:image、JSON-LD、CSP/安全响应头、版本页脚。
- [x] 集成测试 `tests/api.rs`：8 个测试；前端 `bun test tests` 10 个测试；E2E 117 个断言，0 console error / pageerror。
- [x] 前端纯 JS：Svelte 5 + Bits UI + Tailwind v4 + ProseMirror + Yjs；标题 H1–H3 与大纲；「⋯」菜单；方形缩略图；细滚动条；远端 Anon 5 秒淡出/失焦隐藏；版本号 `v0.0.1`。
- [x] Android 过渡版：Kotlin + Compose + WebView 外壳、服务器设置、底栏、图片选择、系统下载、外链、断网重试、主题同步；Release APK 已签名。
- [x] 私有 GitHub 仓库与初始提交；公开信息已清理（无内网 IP、本地路径、密钥、真实数据）。

## 验收门禁

- 每个里程碑：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`、`bun run lint`、`bun test tests`、`bun run build`、Playwright E2E 全绿。
- 新增/修改逻辑有测试；安全改动逐行 review 并补攻击用例（Origin/CSRF、越权、路径穿越、XSS、限流、私密附件）。
- 视觉改动过桌面浅/深、移动端、多语言截图 QA。
- 不擅自 commit / push / tag / 部署；正式发布需用户验收。
