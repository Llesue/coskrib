# 更新日志

## v0.0.2 - 2026-12-31

### Added

- 文档代际与 WebSocket 重连 state vector 差异同步，历史恢复或原生覆盖后旧客户端会被硬重置。
- 应用层 ping/pong 心跳与客户端看门狗/服务端超时、`snapshot_ack`/`snapshot_requested`、`sync_state` 中的 `snapshotStale` 以及页面卸载快照 keepalive 接口。
- 编辑申请通过后的 `access_granted` 实时事件，以及按分享令牌跟踪活跃订阅以精确撤销。

### Changed

- 快照持久化改为单写者 + 节流（首次改动后 1.8 秒、至少间隔 3 秒），带版本号与 state vector 校验，下载导出前强制刷新最新快照。
- 实时保存状态改为跟随轻量 `update_ack`，在线人数按身份去重，空闲房间 30 分钟后刷写并淘汰，优雅退出会在 8 秒内关闭活跃 SSE/WebSocket 流并刷写脏房间。
- 文稿列表对尚未加入的身份始终在顶部列出 `/main`；锁定文章的编辑申请批准后在线申请人无需刷新即可编辑；修改 PIN 后被踢的分享链接读者会重新检查访问权限而不再卡在 PIN 门。

### Fixed

- 移动端输入法组合输入期间缓冲远端文档/awareness 更新，避免中间文本进入快照或全量上传，并在 `compositionend` 丢失时自动恢复。
- 移动端编辑器卡片改为弹性填满可用 WebView 高度，不再使用固定 `100dvh - 190px` 最小高度，消除底部导航上方的大片留白。
- 附件删除与孤儿清理会检查快照新鲜度，ZIP 导出附件引用扫描修复 UTF-8 字节边界 panic，旧快照或重复快照不再覆盖新内容。

### Performance

- Android 键盘动画改为 edge-to-edge + `adjustNothing`，由布局阶段单源计算 IME inset，动画期间冻结 WebView 尺寸并配合裁剪一次性调整，底部导航保留在键盘后方，WebView 壳内禁用 Web `visualViewport` 键盘启发式、移除吸顶头/格式栏模糊并用 `requestAnimationFrame` 合并视口更新。
- 图片上传与 ZIP 打包移至后台线程并通过信号量限流，增加按身份上传限流与按文章配额，避免阻塞异步运行时。

### Security

- 身份 Cookie（`wr_id`）改用绑定应用密钥的 HMAC 签名，指纹仅用于分配昵称，评论响应不再暴露 identityId，身份创建增加限流，匿名号分配不再全表扫描。
- 管理后台会话 Cookie 绑定当前 `ADMIN_TOKEN`，PIN 解锁移除跨 IP 全局锁死但保留按 IP 限流，Android 外部深链在添加未知服务器前必须确认。
- 撤销 Owner 设备会踢出其实时订阅并移除无其他有效 Owner 设备的成员身份，仍持有有效 Owner 设备的身份不能作为普通成员被移除。
- Markdown 渲染增加嵌套深度上限与线性工作量预算防止二次方解析，实时 awareness 负载校验并绑定每订阅唯一 client ID，WebSocket 增加消息速率限制且每条消息原子校验权限与代际。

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
