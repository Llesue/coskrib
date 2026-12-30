# Coskrib

[English](README.md) | 简体中文

![Coskrib 网页端与移动端](docs/screenshot.png)

一张实时的共享纸：多人同时编辑**同一篇文档**（Google Docs 式所见即所得），带标题 H1–H3 与侧边大纲、匿名身份 `AnonNNNN`、实时光标与在线状态、统一的方形图片缩略图 / 灯箱、Owner / 公开私密 / 4 位密码 / 锁定编辑、Markdown / 纯文本导出，以及由 Rust 直出的 SEO 首屏。Android 客户端使用 Kotlin + Jetpack Compose 原生外壳 + 系统 WebView 加载 Web 版完整界面与 Yjs WebSocket 协作（一套界面，双端一致）。

- **单个 Rust 二进制**：HTTP API、WebSocket/SSE、SQLite 持久化、Yjs 权威合并、SEO 页面、静态资源全部在 `writer` 一个进程里；运行时不依赖 Node。
- **纯 JavaScript 前端**：Svelte 5 + Bits UI（headless、无样式、可访问）+ Tailwind CSS v4 + Vite + ProseMirror + Yjs；仓库内没有 TypeScript 代码、没有 `tsconfig`。
- **实时协作**：Yjs（浏览器）↔ `yrs`（Rust 服务端权威合并）。WebSocket 是唯一可编辑通道；SSE 是只读实时流兼 WebSocket 不可用时的自动降级通道。

## 快速开始

前置：Rust（1.85+，本项目在 1.100 验证）、Bun（或 npm/pnpm）、SQLite 由 `rusqlite` 内置编译，无需系统安装。

```bash
# 1. 构建前端（产物在 web/dist，构建期会被 rust-embed 内嵌进二进制）
cd web
bun install
bun run build
cd ..

# 2. 构建并运行 Rust 服务
cargo build --release
BIND_ADDR=0.0.0.0:3000 DATA_DIR=./data ./target/release/writer
```

打开 `http://localhost:3000` 会跳转到 `/main`。`data/` 目录会保存 `writer.db`（SQLite）、`uploads/`（图片原图）与 `.cache/`（缩略图和灯箱预览衍生物），部署时记得持久化并备份。

> 如果只想在本机运行，前端可以直接 `bun run dev`（默认 5173，代理 `/api`、WebSocket 到 `VITE_API_TARGET`，默认 `http://127.0.0.1:3000`），后端 `cargo run`。

### 部署为 systemd 常驻服务

仓库里的 `deploy/writer.service` 是部署单元示例（程序目录 `/opt/writer`，二进制 `/opt/writer/bin/writer`，数据目录 `/var/lib/writer`，监听 `0.0.0.0:3100`）：

```bash
install -d /opt/writer/bin /var/lib/writer
install -m 755 target/release/writer /opt/writer/bin/writer
cp deploy/writer.service /etc/systemd/system/writer.service
systemctl daemon-reload
systemctl enable --now writer.service
systemctl status writer.service --no-pager
```

查看日志与重启：

```bash
journalctl -u writer.service -f
systemctl restart writer.service
```

部署到局域网 IP 且没有域名时，`PUBLIC_BASE_URL` 可以留空（canonical / sitemap 会按请求的 `Host` 生成）；以后绑定域名并上 HTTPS 时设置 `PUBLIC_BASE_URL=https://example.com`、`SECURE_COOKIES=true`。

### 构建 Android 客户端

Android 工程位于 `android/`（Kotlin + Compose 原生外壳 + 系统 WebView，包名 `com.coskrib.app`，minSdk 29 / targetSdk 36，已开启 R8 压缩/资源裁剪），版本号直接读取仓库根目录 `VERSION`。签名配置来自本地的 `android/keystore.properties` 与 keystore 文件（均已 `.gitignore`，不要提交）：

```bash
cd android
export ANDROID_HOME="$HOME/android-sdk" ANDROID_SDK_ROOT="$HOME/android-sdk"
./gradlew --no-daemon assembleRelease
# 产物：app/build/outputs/apk/release/app-release.apk（已签名）
adb install -r app/build/outputs/apk/release/app-release.apk
```

也可以把重活交给远程构建机：

```bash
WRITER_BUILD_HOST=build-box \
  ./scripts/remote.sh 'cd android && ANDROID_HOME="$HOME/android-sdk" ./gradlew --no-daemon assembleRelease'
```

Android 客户端是 Kotlin + Compose 原生外壳 + 系统 WebView：页面直接加载已加入服务器的 Coskrib Web 版（编辑器、评论、历史、分享、设置、管理后台和 Web 完全一致；实时协作直接复用 ProseMirror + Yjs + WebSocket）；原生外壳负责首次服务器配置、多服务器列表与切换、底栏「文稿 / 我的 / 设置」、Cookie 隔离与清除、主题/状态栏同步、系统返回与路由同步（返回手势优先关闭页面内菜单/面板/弹窗）、图片与 Markdown 文件选择、系统下载、外链跳转、`writer://` 深链/分享目标/快捷方式、快速打开文稿地址、相机扫描配对二维码。正式版 APK 作为 GitHub Release 资产发布，仓库内 `bin/coskrib-android.apk`（约 2.4 MB）为本地构建产物（已 gitignore）。

## 功能一览

| 能力 | 行为 |
| --- | --- |
| 实时共享文档 | 所有人在同一份 ProseMirror 富文本文档里直接输入；字符级合并、无提交按钮、无“每人一条”留言；`Ctrl/⌘+Z` 只撤销自己的操作 |
| 匿名身份 | 浏览器指纹（本地哈希）+ HttpOnly 身份 Cookie → `AnonNNNN`（数字随机且稳定）；指纹只用于昵称，不作为权限凭据 |
| 在线与输入提示 | Yjs awareness：远端光标显示 `AnonNNNN` 名字标签与选区颜色；输入时标签全不透明，停止输入 5 秒后变淡（`opacity: .42`），对方失焦/切走时隐藏其光标；工具栏右侧显示在线头像，成员输入时显示「AnonNNNN 正在输入…」 |
| 所见即所得格式 | 加粗、斜体、下划线、删除线（红色线条）、spoiler、行内代码、代码块（可带语言）、引用、链接、内联图片、**标题 H1–H3**、分割线；剧透默认隐藏、点击才显示、鼠标移开 5 秒后重新覆盖；仍不支持列表、表格、原始 HTML；粘贴外部富文本会过滤降级 |
| 标题与大纲 | Markdown 快捷输入 `# `/`## `/`### ` 或快捷键 `Ctrl/⌘+Alt+1/2/3` 创建标题（转换后光标留在标题内，`Ctrl/⌘+Alt+0` 还原正文）；顶部工具栏不再显示 H1–H3/引用/代码/分割线/剧透按钮，功能与快捷输入保留。存在标题时，≥960px 右侧显示粘性大纲（中屏允许挤占编辑区），大纲与编辑卡片顶部对齐、Header 贯穿编辑区与大纲两栏；更窄屏幕通过顶部「大纲」按钮打开右侧抽屉，自动高亮当前章节并支持点击跳转；SEO 首屏按 `h2/h3/h4` 语义输出 |
| Markdown 快捷输入 | `**粗体**`、`*斜体*`、`__下划线__`、`~~删除线~~`、`||剧透||`、`` `代码` ``、`[文字](https://…)`、`# ` 标题、`> ` 引用、`----` 分割线、```` ```语言 ```` + 空格代码块；代码块末尾输入 ```` ``` ```` + 回车退出；工具栏只保留撤销/重做、B/I/U/S、链接、图片，快捷键（`Ctrl/⌘+B/I/U`、`Shift+X`、`Shift+P`、`E`、`Alt+C`、`Shift+9`、`K`）仍可用 |
| 图片与灯箱 | 编辑器内右键「上传图片…」，或工具栏图片按钮 / 直接粘贴截图 / 拖入图片；编辑器与 SEO 页统一使用 32×32 px 方形缩略图（`object-fit: cover`，图片右侧留出光标净空）；点击打开灯箱看压缩预览图，支持桌面滚轮以鼠标位置为中心缩放、拖动平移，手机双指捏合以两指中点为中心缩放、单指拖动，带复位按钮与缩放百分比；可下载原图（服务端生成衍生图/去 EXIF/防盗链/隐藏原文件名） |
| 右键菜单 | 编辑区右键提供查看大图/链接操作、上传图片、加粗、斜体、下划线、删除线、复制为 Markdown/富文本、导入 Markdown；剧透、行内代码、代码块、引用、插入分割线与标题的菜单入口隐藏，功能保留 |
| 顶部菜单与下载 | 顶部操作区包含实时状态、认领 Owner、大纲（窄屏）、评论、复制链接、主题切换、新建与「⋯」；「⋯」内保留专注模式、高对比度、界面语言、个人设置、下载、成员管理（Owner，带待处理编辑申请数量）、锁定、文章设置、历史版本与删除文章；下载在桌面/宽屏为右侧独立浮动二级菜单（放不下时自动翻到左侧并保持在视口内，一级菜单不增高），手机端为独立二级面板（带返回）；`评论 / 查找文档 / 复制链接` 不再放在更多菜单里。Footer 中间只保留 `COSKRIB · 公开/私密/已锁定 · 隐私说明 · 版本号` 一组居中，右侧只保留字符数；header 贯穿编辑区 + 大纲栏，无大纲时与编辑卡片同宽；文章顶栏始终只显示 `/slug`，不展示域名和端口。手机端文章页顶部未吸顶时完全透明，吸顶后才显示横向铺满屏幕宽度的毛玻璃背景；在线状态只留小头像；有评论时标题栏显示评论徽标并在新评论到达时播放小动画（本人评论与删除不播放） |
| 版本号与隐私说明 | 编辑卡片下方居中显示「隐私说明 · 版本号」，editor footer 右侧只保留字符数与上传提示；新建页、PIN 门、404、加载页、SEO 页脚与 `/api/health` 均显示版本/隐私入口。`/privacy` 隐私说明页（Rust SSR + SPA 可直接访问）；单一版本来源为仓库根目录 `VERSION`（当前 `0.0.2`），后续开发期使用 `beta.N` 后缀 |
| 新建 | `/new` 表单可自定义 URL 或随机生成；任何不存在的单段地址（如 `/newarticle`）显示「创建这篇文章」并成为 Owner；`/main` 初始无主，第一位点击「认领 Owner」的浏览器成为 Owner |
| 公开 / 私密 | 公开：拿到链接即可查看；未锁定时打开即自动成为成员并可编辑。私密：进入需 4 位数字密码，修改密码或转为私密时立即断开所有非 Owner 实时连接 |
| 锁定编辑 | 锁定后**已有成员和 Owner**继续实时编辑；**新访客只读**（工具栏禁用、无法写入、仍可下载）；Owner 解锁后，已打开的只读访客会自动升级为成员 |
| Owner | 可设置公开/私密、修改 4 位 PIN、锁定/解锁、开关搜索引擎收录、删除整篇文章；也可以像其他成员一样直接选中删除正文内容 |
| 删除 | 设置或「⋯」菜单 → 删除文章，需输入完整 slug 确认；所有在线成员被带回文稿列表（宽屏 `/main`，手机 `/library`） |
| SEO | Rust 为每篇公开文章直出 `<title>`、description、canonical、Open Graph、Twitter Card、JSON-LD 与已发布正文 HTML；私密文章只返回通用壳 + `X-Robots-Tag: noindex, nofollow`；不存在的地址返回真实 404；`/robots.txt`、`/sitemap.xml` 动态生成；公开文章图片可无 Cookie 抓取（用于 `og:image`），私密图片需要鉴权 |
| 收录开关 | 公开文章默认允许收录；Owner 可在「文章设置」关闭，关闭后加 `noindex` 并移出 `sitemap.xml`；私密文章永不收录 |
| 主题与适配 | 暖纸张浅色 / 深色主题（本地存储，深色下编辑卡片与背景明度区分更清楚）；桌面、平板、手机响应式；手机端滚动时 header 吸顶并收成紧凑一行（吸顶时才显示全宽毛玻璃背景），输入时隐藏顶部工具栏并在键盘上方停靠紧凑格式栏；加载界面与内容交叉淡入淡出（尊重 `prefers-reduced-motion`）；远端光标 `AnonNNNN` 标签移动带 300ms 平滑动画；统一细滚动条（浅/深色自动适配，弹窗滚动内容在内层容器中滚动，外层圆角裁切滚动条，露出的小三角不再出现）；完整中/英文界面切换：默认随浏览器语言自动选择中文/英文，手动选择持久化，文章页与 `/me`、`/privacy`、`/new` 等无文章页（BareHeader）以及管理后台均可切换；API 错误按错误码本地化，导出 HTML/PDF/Markdown/纯文本跟随当前语言，管理后台日志事件显示可读标签 |
| 个人设置（`/me`） | 昵称/头像、我的文章列表（创建/加入/收藏/置顶/搜索）、回收站、最近动态、恢复 Owner；手机端收敛为当前服务器资料卡（头像/昵称编辑展开、Anon 编号、加入/ Owner/收藏统计与 Owner 恢复二级面板）；底部返回按钮智能回到进入前的页面（无站内历史时兜底 `/main`）；文字头像统一为匿名编号后两位 `NN` 的圆形头像（评论/在线/个人设置一致） |
| 评论 | 桌面端评论按钮在面板打开时显示数量，关闭即隐藏；手机端标题栏在有评论时常驻评论徽标并在新评论到达时播放小动画；评论卡片只保留头像、作者、时间、引用与正文；删除按钮放在卡片右上角（仅作者/Owner 可见） |
| 管理后台 | `/admin` 使用 `ADMIN_TOKEN` 登录：概览统计（文章/回收站/身份/附件/评论/成员/分享/快照/上传占用）、文稿管理（搜索、状态筛选、分页、打开、二次确认软删除、恢复）、回收站、身份列表（搜索、Owner/加入/评论统计）、全站日志（事件、级别、关键字筛选与分页）、全站设置分组（品牌与外观/语言与隐私）与前后端校验；顶部使用与 Web 一致的 Co 标识 |
| Android 客户端 | Kotlin + Compose 原生外壳 + 系统 WebView：底栏为「文稿 / 我的 / 设置」，底栏背景延伸至屏幕下边缘（按钮仍位于手势条上方）；文稿首页是手机优先的简洁文章列表（「文稿地址」输入框 + 打开、新建、更多里的回收站/动态/隐私），点击进入极简文章页（顶部返回 + `/slug` + `⋯`，有评论时显示评论徽标；格式工具只在键盘上方出现，在线状态只留小头像，footer 只留保存状态；顶部未吸顶透明、吸顶后全宽毛玻璃）；「我的」只展示当前服务器上的个人资料（头像/昵称编辑展开、Anon 编号、加入·Owner·收藏统计 + Owner 恢复二级面板）；设置为一屏 5 行分组（外观/服务器/加入与配对/数据与隐私/关于）+ 二级页，从设置点「文稿」不会再错误停在「我的」；多服务器添加/切换/重命名/移除（默认名称含端口；每台服务器 Cookie 用 Android Keystore 加密快照并按服务器隔离）、主题支持跟随系统/浅色/深色并实时同步页面与外壳、系统返回优先关闭页面内菜单/面板/弹窗并再返回上一级、图片与 Markdown 文件选择、系统下载、外链、深链/分享/快捷方式、扫描配对二维码、PDF 视图通过原生 `PrintManager` 调起系统打印；「Co」新图标（自适应图标前景按 Web 图标比例对齐）；R8 压缩后 APK 约 2.4 MB |

### 权限模型

| 场景 | 查看 | 编辑 | 说明 |
| --- | --- | --- | --- |
| 公开、未锁定 | 所有人 | 打开页面即自动加入成员，可编辑 | 新浏览器首次 GET 文档状态即入成员表 |
| 公开、已锁定 | 所有人 | 仅 Owner + 已加入成员 | 新访客只读；解除锁定后新访客下次打开即可编辑 |
| 私密、未锁定 | Owner 或输入正确 PIN 的浏览器 | 输入 PIN 后自动加入成员，可编辑 | PIN 5 次错误锁定 10 分钟（按文章 + IP） |
| 私密、已锁定 | Owner 或输入正确 PIN 的浏览器 | 仅 Owner + 已加入成员 | 锁定期间新输入 PIN 的访客只读 |

**Owner 身份**通过创建文章时下发的 HttpOnly Cookie（`wr_o_<articleId>`）识别。可在「文章设置 → Owner 恢复与设备配对」生成一次性恢复码，或在另一台设备配对（Web 端显示二维码，Android 扫码）继承 Owner 身份；已配对设备可在同一面板查看和撤销。

**匿名名字**由浏览器指纹哈希映射，指纹在本机计算，仅哈希发给服务端；指纹只用于分配昵称，不再作为身份凭据。身份由 HMAC 签名的 HttpOnly `wr_id` Cookie 认证：清除 Cookie 会生成新的匿名身份，客户端提交他人的指纹无法恢复已有身份。上传限流为每个身份每 10 分钟 60 次，单篇文章最多 200 个附件 / 256 MB；ZIP 导出最多 100 个附件 / 64 MB。

## Markdown 方言（导出与 SEO 渲染）

| 语法 | 渲染 |
| --- | --- |
| `**文字**` / `***文字***` | 加粗 / 加粗斜体 |
| `*文字*` | 斜体 |
| `__文字__` | 下划线 |
| `~~文字~~` | 删除线（红色线条） |
| `----` / `***` / `___` | 水平分割线（SEO 页渲染为 `<hr class="md-hr" />`） |
| `\|\|文字\|\|` | spoiler（编辑器/查看页悬停或点击显示） |
| `` `代码` `` | 行内代码 |
| ```` ```语言 ... ``` ```` | 代码块（围栏长度随内容自动加长） |
| `# 标题` / `## 标题` / `### 标题` | 一级至三级标题（SEO 页渲染为 `h2`/`h3`/`h4`，仅支持前三档） |
| `> 文字` | 引用 |
| `[文字](https://…)` / `[文字](mailto:…)` | 链接（仅 http/https/mailto；`rel="nofollow ugc noopener noreferrer"`） |
| `![alt](/api/articles/<slug>/attachments/<id>)` | 仅允许本文附件地址的图片；外部图片在 SEO 渲染中降级为文字 |

普通文字里的 Markdown 控制字符由编辑器在快照里转义。服务端 `src/markdown.rs` 对快照再做一次严格转义渲染（不信任客户端 HTML），并负责 `.md` 快照 / `.txt` 导出与 SEO 首屏的一致性。

## 配置项

| 环境变量 | 默认值 | 说明 |
| --- | --- | --- |
| `BIND_ADDR` | `0.0.0.0:3000`（或 `0.0.0.0:$PORT`） | 监听地址；`PORT` 也可用 |
| `DATA_DIR` | `./data` | SQLite `writer.db`、原图 `uploads/` 与衍生物缓存 `.cache/` 所在目录 |
| `PUBLIC_BASE_URL` | 自动从请求 `Host` 推导 | 生成 canonical / OG / sitemap / 导出里的绝对地址；生产强烈建议显式设置，如 `https://example.com` |
| `SECURE_COOKIES` | `false` | HTTPS 部署时设为 `true`（Cookie 加 `Secure`；也会影响默认推导的 URL scheme） |
| `TRUST_PROXY` | `false` | 仅在可信反代后面设为 `true`，才会采用 `X-Forwarded-Proto` / `X-Forwarded-For`（用于 URL scheme 与 PIN 限流 IP） |
| `APP_SECRET` | 首次启动随机生成并存库 | ≥32 字节的 hex（64 个 hex 字符）；用于私密访问令牌 HMAC。多实例共享数据库时才需要显式设置 |
| `RUST_LOG` | `writer=info` | tracing 日志过滤 |

健康检查：`GET /api/health` 返回 `{"status":"ok","version":"0.0.2"}`，版本号由仓库根目录 `VERSION` 经 `build.rs` 注入，与前端、SEO 页脚和 Android `versionName` 保持一致。

### 反向代理提示

- WebSocket：`/api/articles/<slug>/ws` 需要 `Upgrade` / `Connection` 头。
- SSE：`/api/articles/<slug>/events` 需要关闭响应缓冲（Nginx `proxy_buffering off;` / `X-Accel-Buffering: no` 已在响应中设置）。
- 保留原始 `Host`，设置 `PUBLIC_BASE_URL=https://你的域名`、`SECURE_COOKIES=true`、`TRUST_PROXY=true`。
- 上传接口最大 8 MB 图片（请求体上限 9 MB），按需调整反代 `client_max_body_size`。

## 架构

```
浏览器
  ProseMirror (WYSIWYG) + Yjs (CRDT) + Awareness
      │ WebSocket  /api/articles/:slug/ws       （编辑：document update / awareness / snapshot）
      │ EventSource /api/articles/:slug/events  （只读兜底：sync_state + 增量更新 + 状态事件）
      ▼
Rust 单进程 (Axum)
  ├─ identity：指纹 → AnonNNNN，HttpOnly Cookie
  ├─ auth：Owner Cookie、PIN（Argon2）、HMAC 访问令牌、限流
  ├─ Room：内存 yrs::Doc + awareness 缓存 + 订阅者广播 + 防抖持久化
  ├─ SQLite：articles / documents(state BLOB, content_md, content_text) / attachments / members / identities
  ├─ 文件：DATA_DIR/uploads/<articleId>/<attachmentId>.<ext>（原图）与 DATA_DIR/.cache/（缩略图/预览）
  ├─ SEO：Markdown→安全 HTML；按文章直出首屏；robots / sitemap / 404 / noindex
  └─ 静态资源：Vite 构建产物（rust-embed 内嵌）
```

### 实时协议要点

- 连接时服务端发送 `sync_state { update, generation, stateVector }`（完整 Yjs 状态）与缓存中的 awareness；重连时客户端通过 `?sv=` 带上 state vector，服务端只回缺失的差异，编辑者也只上传本地 state vector 差异（只读客户端不上传）。历史恢复/原生覆盖后若 generation 不匹配，客户端丢弃旧本地 CRDT 状态并重新加载；服务端拒绝旧代际订阅者的 update/snapshot。
- 客户端发送：`update`（带序号的 Yjs 增量）、`awareness`（y-protocols 二进制，校验并绑定每订阅唯一 client ID）、`snapshot`（单写者，首次改动后 1.8 秒且至少间隔 3 秒：Markdown + 纯文本 + state vector + 序号）与 `pong`。服务端对已应用的编辑回复 `update_ack`（驱动实时保存提示），按 state vector/版本校验快照，只存储非过期快照并回复 `snapshot_ack`；页面隐藏/卸载只在快照变脏时通过 `POST /api/articles/<slug>/snapshot` 刷写，下载前强制刷新最新 HTTP 快照。
- 服务端向订阅者推送：`sync_state`（含 `snapshotStale`）、`doc_update`、`update_ack`、`awareness`、`awareness_remove`、`presence`（身份去重）、`article_updated`、`comments_updated`、`snapshot_ack`、`snapshot_requested`、`access_granted`、`access_revoked`、`article_deleted`、`identity_banned`、`doc_replaced` 和 `error`。
- 服务端每 25 秒发送应用层 ping；客户端回复 pong，若 60 秒内没有收到任何服务端消息则强制重连，服务端 70 秒内没收到 pong 则断开。每连接有速率限制（突发 300，持续 100 条/秒）。
- 只读/被撤销权限的连接无法提交 `update`/`snapshot`/`awareness`；每条消息都重新做原子权限与代际校验，并处理房间关闭/握手竞态。撤销分享链接只踢依赖该令牌的会话；修改 PIN 踢出所有非 Owner（客户端会重新检查访问权限，不再一律跳到 PIN 门）；移除成员发送 `identity_banned`；批准编辑申请发送 `access_granted`。
- 客户端 WebSocket 断开或 2.2 秒内未连上时，自动打开 SSE 只读同步并在后台按退避重连 WebSocket；恢复后关闭 SSE 并自动恢复编辑。SSE 模式下发送的任何编辑都会被客户端禁用（服务端也不接受）。

### 数据与持久化

- Yjs 文档状态在内存中由 `yrs` 权威合并；有改动后约 180ms 防抖写回 `documents.state`（同时持久化 `state_version`）；优雅退出会刷写所有脏房间，无订阅者且空闲 30 分钟的房间会先刷写再淘汰；文章删除时停止写回。
- Markdown/纯文本快照采用单写者 + 节流，带版本号并通过 state vector 校验（`documents.snapshot_version`），旧快照不会覆盖新内容；自动快照只在状态/版本匹配时捕获。编辑客户端没刷写就断开时，服务端看门狗会向一位在线编辑者发送 `snapshot_requested`，或下个连接在 `sync_state` 看到 `snapshotStale` 后补刷；快照更新 `articles.updated_at`（sitemap `lastmod` 来源）。
- 超过 24 小时且不再出现在快照 Markdown 中的上传附件会由后台任务清理（启动 2 分钟后首次执行，之后每小时一次）。
- 删除文章会级联删除文档、成员关系、附件记录并移除对应上传目录。

## 开发与测试

```bash
# 后端格式 / Lint / 单元 + 集成测试（22 个单元测试 + 18 个集成测试，含真实 WebSocket/SSE 协议测试）
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked

# 前端 Lint / 单测 / 生产构建（21 个测试，覆盖 Markdown 序列化、i18n 与实时 Provider 状态/代际/心跳行为）
cd web
bun run lint
bun test tests
bun run build
```

端到端浏览器 QA 脚本在 `scripts/e2e.mjs`（Playwright/Chromium，覆盖多客户端实时合并、并发输入、端到端光标/正在输入/5 秒淡出/失焦隐藏、标题与大纲、header 对齐、剧透悬停/点击/5 秒重盖、删除线红色、分割线、右键格式菜单、工具栏/撤销重做、右键与工具栏上传图片、32px 方形缩略图、灯箱、「⋯」菜单下载/锁定/设置、弹窗滚动条与圆角、版本号与隐私说明页、SEO、锁定与解锁升级、私密 PIN、错误 PIN、PIN 轮换、SSE 降级与自动恢复、深色/移动端与删除流程，共 219 个断言，覆盖管理后台登录/文稿管理/回收站恢复/身份搜索/日志筛选/设置校验、文稿地址打开、成员管理与解除封禁、手机评论徽标与新评论动画、系统返回逐层关闭面板、下载二级浮层/面板、弹窗滚动条裁切、加载过渡、远端光标 300ms 动画、移动端输入法组合期间远端更新缓冲、未加入身份默认显示 `/main` 等）：

```bash
# 1. 构建并启动一个使用空 DATA_DIR 的服务（推荐 3000 端口；管理员测试需要配置相同的 token）
ADMIN_TOKEN=e2e-admin-token DATA_DIR=/tmp/writer-e2e-data BIND_ADDR=127.0.0.1:3000 ./target/debug/writer &

# 2. 在已安装 Playwright + Chromium 的环境运行
cd web && bun install && cd ..   # 若尚未安装前端依赖
E2E_BASE=http://127.0.0.1:3000 E2E_ADMIN_TOKEN=e2e-admin-token E2E_SHOTS=/tmp/writer-e2e-shots \
  PLAYWRIGHT_MODULE=playwright CHROME_PATH=/path/to/chrome \
  node scripts/e2e.mjs
```

远程构建脚本 `scripts/remote.sh` 用于把工程同步到构建机执行重活（编译、测试、浏览器 QA）；默认读取环境变量 `WRITER_BUILD_HOST` 或本地 `.build-host`（已在 `.gitignore` 中忽略，不要提交构建机信息）。

## 目录结构

```
src/
  main.rs / lib.rs       启动、路由装配、后台清理、衍生物迁移、安全响应头
  config.rs              环境配置与常量（uploads/ 与 .cache/ 路径）
  db.rs                  SQLite 连接、迁移（0001–0006）、密钥
  repo.rs                身份 / 文章 / 文档 / 附件 / 成员 SQL
  crdt.rs                yrs 封装（Yjs update v1/state vector 编解码与 awareness 校验）
  realtime.rs            Room / 订阅者 / awareness 缓存 / 防抖持久化 / 事件枚举
  auth.rs                指纹身份、Owner Cookie、PIN（Argon2）、HMAC 访问令牌、限流
  routes/                身份、文章、附件与导出、WS/SSE、评论、历史、成员、管理后台、页面路由
  markdown.rs            Markdown 快照 → 安全 HTML（SEO / 无 JS 首屏）
  seo.rs                 head/OG/JSON-LD、robots.txt、sitemap.xml、公开页 HTML
  native_doc.rs / zip.rs 原生快照与 ZIP 导出
  audit.rs / models.rs / error.rs / state.rs
migrations/0001–0006      初始化、媒体衍生物、协作功能、英文站点默认值、文档代际与快照版本、签名身份/设备字段
tests/api.rs             后端集成测试（真实 TCP + reqwest + tokio-tungstenite + SSE）
web/
  index.html             服务端注入标记与 SPA 入口
  src/lib/               api / fingerprint / format / realtime / i18n / theme / site / backstack
  src/lib/editor/        ProseMirror schema、input rules、Markdown 序列化、spoiler、图片、搜索、CollabEditor
  src/components/        Svelte 5 组件（Workspace、LibraryPage、MePage、AdminPage、MembersDialog、HistoryDialog…）
  src/app.css            Tailwind v4 + 设计 token、浅/深主题、响应式、动画
  tests/                 markdown / i18n 单测（bun:test）
docs/                    架构/部署/API/OpenAPI 与 README 截图
scripts/
  remote.sh              同步到构建机执行命令
  e2e.mjs                Playwright 端到端 QA（219 断言）
  backup.sh / restore.sh SQLite 在线备份与恢复（含 uploads/ 与 .cache/）
android/                 Kotlin + Compose 原生外壳 + 系统 WebView Android 客户端
CHANGELOG.md / CHANGELOG.zh-CN.md / release-notes/
VERSION                  版本号单一来源（当前 0.0.2）
```

## 已知边界（当前版本有意不做 / 后续可加）

- **单进程**：房间与防抖持久化 worker 在进程内；不支持多实例水平扩展（单二进制 + SQLite 的目标部署形态）。
- **Web 离线编辑合并**：已有 PWA manifest 与 Service Worker 壳缓存，但离线状态只提示“当前离线”，离线编辑后自动合并尚未实现。
- **服务端首屏语言**：SPA 客户端界面支持中/英完整切换；Rust 直出的 SEO/404/隐私首屏仍以中文为主，切换语言后由 SPA 接管为所选语言。
- **Android 客户端形态**：采用 Kotlin + Compose 原生外壳 + 系统 WebView（一套 Web 界面，双端一致）；离线页面、键盘/输入法动画由系统 WebView 决定；多服务器 Cookie 由 WebView 按域名隔离（同域名不同端口会共享 Cookie，身份与历史存储按 origin 隔离）。早期“完全原生编辑器 + 原生 Yjs CRDT”试验版已移除。
- **公开目录**：没有 `/explore` 列表；公开可收录文章通过 `sitemap.xml` 与分享链接被发现。
- **代码块高亮**：代码块只做等宽排版，不做语法着色。
- **PIN 门状态**：停留在 PIN 门页面时，如果 Owner 把文章从私密改回公开或删除了文章，页面不会自动感知；刷新即可得到最新状态（已连接的实时成员会收到广播并自动跳转）。
- **权限边界**：浏览器指纹仅用于昵称分配，可被伪造；真实权限依赖服务端签发的 HttpOnly Cookie 与随机令牌。

## 安全说明

- 所有 Cookie 均为 `HttpOnly; SameSite=Lax; Path=/`，HTTPS 下加 `Secure`。
- PIN 使用 Argon2 哈希存储；4 位 PIN 仅为轻量门禁，因此对错误尝试按「文章 + 客户端 IP」限流（5 次 / 10 分钟 → 锁定 10 分钟）；`TRUST_PROXY=true` 时才采信 `X-Forwarded-For`。
- 私密访问令牌使用 HMAC-SHA256 签名并绑定文章、身份、PIN 版本与过期时间；修改 PIN / 转私密会递增版本使旧令牌失效。
- 图片按魔数（PNG/JPEG/GIF/WebP）+ 尺寸校验，原图存于 `DATA_DIR/uploads/`、缩略图与预览存于 `DATA_DIR/.cache/`，均不可直接访问；公开文章图片可无 Cookie 读取，私密文章图片校验身份与访问令牌。
- SEO 首屏只接受本文附件路径的图片和安全协议链接；其余 HTML 一律转义；快照限制 25 万字符。
- 响应带 CSP（`script-src 'self'`、`connect-src 'self' ws: wss:` 等）、`X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY`、`Referrer-Policy: strict-origin-when-cross-origin`、`Permissions-Policy`。
- 日志不记录 Cookie、PIN、访问令牌与正文内容。
