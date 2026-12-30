# Writer 自托管指南

本文覆盖 Docker / Compose 部署、环境变量、管理员后台、备份与恢复、HTTPS 反代、升级与多架构说明。示例中的域名与地址均为占位（`example.com`、`192.0.2.10`、`192.0.2.20`）。

## 快速开始（Docker Compose）

前置：Docker Engine 24+ 与 Compose v2。

```bash
# 可选：在仓库根目录创建 .env（已在 .gitignore 中忽略，不要提交）
# 需要管理员后台时至少设置 ADMIN_TOKEN，HTTPS 部署设置 PUBLIC_BASE_URL
docker compose up -d --build
docker compose ps
curl -fsS http://127.0.0.1:3100/api/health
```

默认映射 `3100:3000`（容器内监听 `3000`），数据持久化在命名卷 `writer-data`（容器内 `/var/lib/writer`）。首次启动会自动创建 SQLite 数据库、执行内嵌迁移并生成 `APP_SECRET`。

`.env` 示例（不要提交到仓库；`.gitignore` 已忽略 `.env`）：

```dotenv
PUBLIC_BASE_URL=https://example.com
SECURE_COOKIES=true
TRUST_PROXY=true
ADMIN_TOKEN=replace-with-a-long-random-token
RUST_LOG=writer=info
```

只监听本机回环、由反代对外时，把 `docker-compose.yml` 的端口改为 `127.0.0.1:3100:3000`。

查看日志与停止：

```bash
docker compose logs -f writer
docker compose down          # 保留命名卷 writer-data
```

### 不用 Compose（docker run）

```bash
docker build -t writer:local .
docker volume create writer-data
docker run -d --name writer \
  --restart unless-stopped \
  -p 127.0.0.1:3100:3000 \
  -v writer-data:/var/lib/writer \
  -e PUBLIC_BASE_URL=https://example.com \
  -e SECURE_COOKIES=true \
  -e TRUST_PROXY=true \
  -e ADMIN_TOKEN='replace-with-a-long-random-token' \
  writer:local
```

容器以非 root 用户 `writer`（UID/GID `10001`）运行，包含 `ca-certificates`、`curl`、`sqlite3`，以及 `writer-backup` / `writer-restore` 两个命令（见备份章节）。

## 环境变量

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| `BIND_ADDR` | `0.0.0.0:3000` | 监听地址；也支持 `PORT` |
| `DATA_DIR` | 容器 `/var/lib/writer`；二进制 `./data` | `writer.db` 与 `uploads/` 所在目录 |
| `PUBLIC_BASE_URL` | 从请求 `Host` 推导 | 生成 canonical / OG / sitemap / 导出绝对链接；生产设置为 `https://example.com` |
| `SECURE_COOKIES` | `false` | HTTPS 部署设为 `true`（Cookie 加 `Secure`） |
| `TRUST_PROXY` | `false` | 仅在可信反代之后设为 `true`，才会采信 `X-Forwarded-For` / `X-Forwarded-Proto` |
| `RUST_LOG` | `writer=info` | tracing 日志过滤 |
| `ADMIN_TOKEN` | 未设置 | 设置后开放 `/admin` 管理后台；留空/未设置时后台禁用 |
| `APP_SECRET` | 首次启动随机生成并存库 | 可选，64 位 hex（≥32 字节），用于私密访问令牌 HMAC；仅迁移/共享数据库时需要保持一致 |

健康检查：`GET /api/health` 返回 `{"status":"ok","version":"..."}`；镜像内置 `HEALTHCHECK`，Compose 也配置了健康检查。

## 管理员后台与 `ADMIN_TOKEN`

- 设置 `ADMIN_TOKEN` 后访问 `/admin` 登录；未设置时 `/admin` 与相关接口全部关闭。
- 建议用高强度随机值：`openssl rand -hex 32`。只放在 `.env` 或 secret 管理里，权限 `600`，不要写进仓库、镜像或日志。
- 登录成功后换取短期 `HttpOnly; SameSite=Strict` 会话 Cookie；反向代理启用 HTTPS 且 `SECURE_COOKIES=true` 时自动带 `Secure`。
- 轮换 token：更新 `.env` 后 `docker compose up -d` 重启即可；旧 token 立即失效。
- 后台可查看全站设置、审计/安全日志、配额与备份状态等；日志本身已脱敏，不记录正文、Cookie 或密钥。

## 备份与恢复

数据目录包含 `writer.db`（SQLite，WAL 模式）与 `uploads/`（图片原图及衍生图）。**不要直接拷贝运行中的 `writer.db`**，请使用 `scripts/backup.sh` 的 `sqlite3 ".backup"` 在线备份。

### 备份

```bash
# 二进制 / systemd 部署（脚本默认 DATA_DIR=/var/lib/writer）
DATA_DIR=/var/lib/writer \
BACKUP_DIR=/var/backups/writer \
  ./scripts/backup.sh
```

```bash
# 容器部署：把宿主机目录挂到临时容器里执行（writer 用户 UID 10001 需要可写）
mkdir -p backups && sudo chown 10001:10001 backups
docker compose run --rm \
  -v "$PWD/backups:/backups" \
  --entrypoint writer-backup \
  writer /backups
```

脚本行为：

1. 用 `sqlite3 "$DATA_DIR/writer.db" ".backup ..."` 生成一致副本并执行 `PRAGMA integrity_check`；
2. 复制 `uploads/` 与 `BACKUP_INFO`；
3. 输出 `writer-backup-<UTC 时间戳>.tar.gz`（权限 `600`）。

可选加密：设置 `BACKUP_PASSPHRASE` 后，优先用 `gpg` 做 AES256 对称加密，输出 `.tar.gz.gpg`；没有 `gpg` 但有 `age` 时用 `age -p`（会交互式提示输入口令，适合手动执行，不适合无人值守 cron）。两者都不可用时脚本报错退出，不会悄悄写出明文。需要明文时显式加 `--no-encrypt`。

```bash
# 非交互加密备份（gpg 会把口令通过 fd 传入，不落盘）
DATA_DIR=/var/lib/writer BACKUP_DIR=/var/backups/writer \
BACKUP_PASSPHRASE='use-a-long-passphrase' \
  ./scripts/backup.sh
```

cron 示例（每天 03:30 UTC 明文备份；长期保留建议改为加密并自行清理旧归档）：

```cron
30 3 * * * DATA_DIR=/var/lib/writer BACKUP_DIR=/var/backups/writer /opt/writer/scripts/backup.sh >> /var/log/writer-backup.log 2>&1
```

无人值守的加密备份建议用 systemd timer 或一层权限 `600` 的 wrapper 脚本：从受保护文件读取口令导出 `BACKUP_PASSPHRASE` 后再调用 `scripts/backup.sh`，并清理超过保留期的旧归档。恢复 `.gpg` 归档时可设置同一个 `BACKUP_PASSPHRASE`（非交互），或留空让 gpg 通过 pinentry 交互提示。

备份包含私密文章密文哈希、Owner 令牌哈希、上传图片等敏感数据，请与生产数据同等保护，建议存到异地并加密。

### 恢复

先停止 Writer 服务，再恢复：

```bash
# 二进制 / systemd（加密归档通过 BACKUP_PASSPHRASE 非交互解密，或留空交互输入）
sudo systemctl stop writer.service
DATA_DIR=/var/lib/writer BACKUP_PASSPHRASE='use-a-long-passphrase' \
  ./scripts/restore.sh /var/backups/writer/writer-backup-20260101T033000Z.tar.gz.gpg
sudo systemctl start writer.service
```

```bash
# Docker Compose
docker compose stop writer
docker compose run --rm \
  -v "$PWD/backups:/backups:ro" \
  --entrypoint writer-restore \
  writer --force /backups/writer-backup-20260101T033000Z.tar.gz
docker compose start writer
```

> 恢复 `.gpg` 归档时脚本默认通过 pinentry 提示输入口令；容器内无 TTY 时请加 `-e BACKUP_PASSPHRASE='...'`（或 `docker compose run` 加 `-it`）非交互解密。

恢复脚本会：

- 按扩展名自动解密 `.gpg` / `.age`；
- 在目标目录同文件系统的临时目录中解包，拒绝绝对路径与 `..` 路径穿越；
- 校验根目录存在 `writer.db`，并在有 `sqlite3` 时执行 `PRAGMA integrity_check`；
- 若 `DATA_DIR` 非空必须加 `--force`，旧目录会被重命名为 `DATA_DIR.pre-restore.<UTC 时间戳>` 以便回滚；
- 尽量保留原 `DATA_DIR` 的权限与属主，上传文件权限随归档保留。

恢复后检查 `GET /api/health` 与页面访问；确认无误再删除 `.pre-restore.*` 目录。建议每季度做一次「备份 → 恢复到临时目录 → 启动临时实例 → 校验」的恢复演练（临时实例可用不同端口与 `DATA_DIR=/tmp/writer-restore-drill`）。

## HTTPS 反向代理

生产环境请让 Writer 只监听 `127.0.0.1` / 内网，由 Caddy 或 Nginx 终止 TLS。必须保留原始 `Host`，透传 `X-Forwarded-For` / `X-Forwarded-Proto`，并支持 WebSocket 与 SSE：

- WebSocket：`/api/articles/<slug>/ws` 需要 `Upgrade` / `Connection` 头；
- SSE：`/api/articles/<slug>/events` 需要关闭响应缓冲（Nginx `proxy_buffering off;`，应用也会发送 `X-Accel-Buffering: no`）；
- 上传请求体上限约 9 MB，反代 `client_max_body_size` 至少 `10m`。

同时设置：

```dotenv
PUBLIC_BASE_URL=https://example.com
SECURE_COOKIES=true
TRUST_PROXY=true
```

> `TRUST_PROXY=true` 只应在 Writer 无法被公网绕过反代直连时启用，否则客户端可伪造转发头影响限流与来源判断。

### Caddy 示例

```caddyfile
example.com {
    encode zstd gzip
    header {
        Strict-Transport-Security "max-age=31536000; includeSubDomains"
        X-Content-Type-Options "nosniff"
        Referrer-Policy "strict-origin-when-cross-origin"
        -Server
    }
    reverse_proxy 127.0.0.1:3100
}
```

Caddy 默认自动处理 WebSocket 与 `X-Forwarded-*`，SSE 也会实时刷新。

### Nginx 示例

```nginx
server {
    listen 443 ssl http2;
    server_name example.com;

    ssl_certificate     /etc/letsencrypt/live/example.com/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/example.com/privkey.pem;

    add_header Strict-Transport-Security "max-age=31536000; includeSubDomains" always;
    add_header X-Content-Type-Options "nosniff" always;
    add_header Referrer-Policy "strict-origin-when-cross-origin" always;

    client_max_body_size 10m;

    location / {
        proxy_pass http://127.0.0.1:3100;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection $connection_upgrade;
        proxy_buffering off;
        proxy_read_timeout 1h;
    }
}

map $http_upgrade $connection_upgrade {
    default upgrade;
    ''      close;
}

server {
    listen 80;
    server_name example.com;
    return 301 https://$host$request_uri;
}
```

HSTS 与证书由反代负责；Writer 自身已输出 CSP 等安全响应头。首次启用 HTTPS 后确认 `PUBLIC_BASE_URL` 为 `https://`，否则 canonical / OG / sitemap 仍会生成 http 链接。

## 升级

1. 升级前先做一次备份（见上）。
2. 拉取新代码/镜像并重建：
   ```bash
   git fetch --tags && git checkout vX.Y.Z
   docker compose build --pull
   docker compose up -d
   docker compose ps
   curl -fsS http://127.0.0.1:3100/api/health
   ```
3. 迁移内嵌在二进制中，启动时自动向前执行；不会自动回滚。若新版本异常，切回旧镜像/旧二进制；涉及结构变更时用升级前备份恢复。
4. `VERSION` 是版本号唯一来源；Release 资产附带 `SHA256SUMS`，下载二进制后可校验：
   ```bash
   sha256sum --check SHA256SUMS
   ```

## 多架构与发布物

- CI（`.github/workflows/ci.yml`）在 push / PR 上运行 Rust fmt、clippy `-D warnings`、`cargo test` 以及前端 lint / test / build。
- 打 `v*` tag 时 `.github/workflows/release.yml` 会：
  - 用 `houseabsolute/actions-rust-cross` 构建 `x86_64-unknown-linux-gnu` 与 `aarch64-unknown-linux-gnu` 两个 Linux 二进制，打包为 `writer-linux-x86_64`、`writer-linux-aarch64`，并发布 `SHA256SUMS` 到 GitHub Release（带 `-` 的 tag 标记为 prerelease）；
  - 验证 `Dockerfile` 可构建（不推送镜像）。
- 发布的 Linux 二进制基于 Debian bookworm（glibc），运行环境需要 `ca-certificates`；其他架构可本地 `cargo build --release`。
- `Dockerfile` 默认构建当前宿主机架构：
  ```bash
  docker buildx build --platform linux/amd64,linux/arm64 -t writer:local .
  ```
  需要 Buildx 与对应 QEMU/builder 支持；不提供忽略 TLS 校验等不安全选项。
- Android 签名 APK 由 `.github/workflows/android.yml` 手动触发或随 tag 构建，仅当仓库配置了 `ANDROID_KEYSTORE_BASE64`、`ANDROID_KEYSTORE_PASSWORD`、`ANDROID_KEY_ALIAS`、`ANDROID_KEY_PASSWORD` 四个 secrets 时执行，否则明确跳过。

## 性能回归基准

`scripts/perf-regression.mjs` 是可选的 Playwright 基准脚本（不进入默认 CI）：

```bash
E2E_BASE=http://127.0.0.1:3100 \
PLAYWRIGHT_MODULE=playwright \
CHROME_PATH=/usr/bin/chromium \
PERF_PAGES=4 \
  node scripts/perf-regression.mjs
```

脚本通过 UI 新建一篇公开文章，输入 4000 字符，采集每帧耗时、输入到下一帧延迟与 longtask，再打开多个页面检查在线人数与远程光标，最后检查控制台错误；任一阈值或错误超限即打印 `FAIL` 并以非零状态退出。常用环境变量：`E2E_BASE`、`PLAYWRIGHT_MODULE`、`CHROME_PATH`、`PERF_SLUG`、`PERF_REUSE=1`（复用已有文章）、`PERF_CHARS`、`PERF_PAGES`、`PERF_TYPE_DELAY`、`PERF_TYPING_P95_MS`、`PERF_TYPING_MAX_MS`、`PERF_FRAME_P95_MS`、`PERF_MAX_LONG_TASK_MS`（完整说明见脚本头部注释）。脚本不会保存截图，也不会修改仓库文件。
