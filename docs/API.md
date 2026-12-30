# Coskrib API 概览

- 推荐使用 `/api/v1/...` 稳定别名；`/api/...` 保留向后兼容。
- OpenAPI 文档：`GET /api/v1/openapi.yaml`（源文件 `docs/openapi.yaml`）。
- 认证：浏览器使用 HttpOnly 身份 Cookie `wr_id`（Owner/私密访问/分享另有对应 Cookie）；
  原生 App 也可以用 `Authorization: Bearer <device-token>`（通过 `/api/v1/me/device-tokens` 创建）。
- 跨站防护：非 GET 请求以及 `/ws`、`/events` 握手的浏览器 `Origin` 必须与 `Host` 匹配，否则返回 403 `origin_forbidden`。

## 常见错误码

| error | HTTP | 含义 |
| --- | --- | --- |
| `identity_required` | 401 | 缺少 `wr_id` 身份 Cookie / 设备令牌无效 |
| `password_required` | 401 | 私密文章需要先输入 PIN/密码 |
| `invalid_pin_format` | 400 | PIN/密码格式不符合 4 位数字或 6–10 位字母数字混合规则 |
| `invalid_pin` | 401 | PIN/密码错误 |
| `too_many_attempts` | 429 | 尝试过于频繁，`retryAfterSecs` 给出等待秒数 |
| `owner_only` | 403 | 仅 Owner 可操作 |
| `read_only` | 403 | 文章已锁定或分享角色为只读/评论，不能编辑正文 |
| `forbidden` | 403 | 被文章封禁或权限不足 |
| `hotlink_blocked` | 403 | 第三方站点引用图片被防盗链拦截 |
| `origin_forbidden` | 403 | 跨站 Origin 请求被拦截 |
| `not_found` | 404 | 文章不存在或已被软删除 |
| `admin_auth_required` | 401 | 管理员未登录 |
| `admin_disabled` | 404 | 服务端未配置 `ADMIN_TOKEN` |
| `payload_too_large` | 413 | 请求体超过限制（上传 8 MB，JSON 64 KB） |
| `snapshot_too_large` | WS error | 文档快照超过 25 万字符上限 |

## 主要资源

- 身份与资料：`/api/v1/identity`、`/api/v1/me/profile`、`/api/v1/me/avatar`、`/api/v1/me/device-tokens`
- 我的文章：`/api/v1/me/articles`、`/api/v1/me/activity`、`/api/v1/me/trash`
- 文章：`/api/v1/articles`、`/api/v1/articles/{slug}`、`restore`、`claim`、`unlock`、`settings(PATCH)`
- 实时：`/api/v1/articles/{slug}/ws`（可编辑 Yjs）、`/events`（SSE 只读降级）
- 图片：`/api/v1/articles/{slug}/attachments`、`/attachments/{id}?variant=thumb|preview|download=1`
- 协作：`members`、`requests`、`request-edit`、`comments`、`shares`、`share`、`recovery`、`recover`、`pair`、`devices`
- 历史与导出：`history`、`history/{id}/diff`、`history/{id}/restore`、`export?format=md|txt|html|pdf|zip`、`stats`、`og.svg`
- 管理：`/api/v1/admin/login`、`logout`、`overview`、`articles`、`articles/{slug}`、`identities`、`trash`、`trash/{slug}/restore`、`logs`、`settings`（需要 `ADMIN_TOKEN` 登录后的管理员会话）
