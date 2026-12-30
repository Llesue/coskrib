# 更新日志

## v0.0.1 - 2026-12-30

首次正式发布。

### Added

- 实时共享文档工作区：ProseMirror 所见即所得、Yjs CRDT WebSocket 合并、SSE 只读降级、远端 `AnonNNNN` 光标与在线状态。
- 匿名身份、公开/私密 PIN、锁定编辑、Owner 认领/恢复码/扫码配对/多设备、成员管理与封禁、编辑申请。
- 评论、历史快照与差异回滚、审计日志、只读/评论分享链接、回收站恢复、收藏置顶和当前服务器个人资料。
- Markdown 导入导出（Markdown、纯文本、网页、PDF 视图、ZIP）、图片上传与 WebP 缩略图、可缩放灯箱、去 EXIF 和防盗链。
- SEO/OG 元数据、动态 sitemap/robots、PWA manifest/Service Worker、中英文界面和隐私说明页。
- 管理后台：概览、文稿管理、回收站、身份列表、可筛选分页日志与带校验的全站设置。
- Android 原生客户端（Kotlin + Compose 外壳 + 系统 WebView）：多服务器管理、加密 Cookie 快照、输入法格式栏、原生打印、扫码配对与 Co 品牌图标。

### Changed

- 手机端精简为「文稿 / 我的 / 设置」、`文稿地址` 打开器、极简文章顶栏和分组设置，桌面布局保持完整。
- 下载在桌面使用带碰撞检测的浮动二级菜单，手机使用独立二级面板；加载界面与内容交叉淡入淡出，远端光标标签移动带 300ms 动画。

### Fixed

- 修复设置切回文稿显示我的、系统返回逐层关闭页面内状态、弹窗滚动条露角、成员解除封禁、评论数量同步和文章恢复流程。

### Performance

- Yjs 增量更新与防抖 SQLite 快照、服务端 WebP 衍生图，以及不依赖 Node 运行时的单 Rust 二进制。

### Security

- HttpOnly/SameSite Cookie、Argon2 PIN、HMAC 私密访问令牌、来源校验、限流、EXIF 清除、CSP 与脱敏日志。
