<script>
  import {
    Copy,
    Crown,
    Ellipsis,
    FileCode2,
    FileText,
    Globe,
    Lock,
    LockKeyhole,
    LockOpen,
    Plus,
    Trash2,
  } from "lucide-svelte";
  import { DropdownMenu } from "bits-ui";
  import BrandMark from "./BrandMark.svelte";
  import ThemeToggle from "./ThemeToggle.svelte";

  let {
    slug,
    article,
    online = 0,
    transport = { mode: "connecting", synced: false },
    patchPending = false,
    navigate,
    onToggleLock,
    onClaim,
    onOpenSettings,
    onDownload,
    onCopyLink,
    onDelete,
  } = $props();

  const host = typeof window !== "undefined" ? window.location.host : "domain.com";

  const liveState = $derived(
    transport.mode === "ws" && transport.synced
      ? "live"
      : transport.mode === "sse"
        ? "fallback"
        : "connecting",
  );
  const liveLabel = $derived.by(() => {
    if (liveState === "live") return `实时 · ${online > 0 ? online : 1}`;
    if (liveState === "fallback") return `只读同步 · ${online > 0 ? online : 1}`;
    return "连接中…";
  });
  const liveTitle = $derived.by(() => {
    if (liveState === "live") return "WebSocket 实时协作已连接";
    if (liveState === "fallback") return "WebSocket 暂不可用，正在通过 SSE 只读同步并自动重连";
    return "正在连接实时协作…";
  });

  function goMain(event) {
    event.preventDefault();
    navigate("/main");
  }
</script>

<header class="site-header">
  <div class="header-left">
    <div class="path-block">
      <p class="path-eyebrow">
        <span>Writer</span>
        <span class="eyebrow-dot">·</span>
        <span>{article.isOwner ? "Owner" : "共享文档"}</span>
        <span class="eyebrow-dot">·</span>
        <span>{article.visibility === "private" ? "私密" : "公开"}</span>
        {#if article.locked}
          <span class="eyebrow-dot">·</span>
          <span class="eyebrow-locked">已锁定</span>
        {/if}
      </p>
      <div class="path-row">
        <a class="header-brand" href="/main" onclick={goMain} aria-label="Writer 首页">
          <BrandMark word={false} />
        </a>
        <h1 class="path-title" title={`${host}/${slug}`}>
          <span class="path-host">{host}</span><span class="path-slash">/</span><span class="path-slug">{slug}</span>
        </h1>
      </div>
    </div>
  </div>

  <div class="header-actions">
    <span class="chip chip-live live-{liveState}" title={liveTitle}>
      <span class="live-dot" aria-hidden="true"></span>
      <span class="chip-label">{liveLabel}</span>
    </span>

    {#if article.ownerless}
      <button class="chip chip-btn chip-claim" type="button" onclick={onClaim} title="认领这篇文档的 Owner 权限">
        <Crown size={14} strokeWidth={2} />
        <span class="chip-label">认领 Owner</span>
      </button>
    {/if}

    <ThemeToggle />

    <button class="btn btn-ink btn-sm new-btn" type="button" onclick={() => navigate("/new")}>
      <Plus size={15} strokeWidth={2.4} />
      <span class="btn-label">新建</span>
    </button>

    <DropdownMenu.Root>
      <DropdownMenu.Trigger class="icon-btn" aria-label="更多操作" title="更多操作：下载、锁定与文章设置">
        <Ellipsis size={18} strokeWidth={2} />
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content class="menu-content menu-content-actions" sideOffset={8} align="end">
          <DropdownMenu.Item class="menu-item menu-item-row" onSelect={onCopyLink}>
            <Copy size={15} strokeWidth={1.9} />
            <span class="menu-title">复制链接</span>
          </DropdownMenu.Item>

          <DropdownMenu.Separator class="menu-sep" />

          <DropdownMenu.Item class="menu-item" onSelect={() => onDownload("md")}>
            <span class="menu-icon"><FileCode2 size={17} strokeWidth={1.9} /></span>
            <span class="menu-copy">
              <span class="menu-title">下载 Markdown <span class="menu-ext">.md</span></span>
              <span class="menu-desc">保留标题、加粗、剧透、代码块等格式语法</span>
            </span>
          </DropdownMenu.Item>
          <DropdownMenu.Item class="menu-item" onSelect={() => onDownload("txt")}>
            <span class="menu-icon"><FileText size={17} strokeWidth={1.9} /></span>
            <span class="menu-copy">
              <span class="menu-title">下载纯文本 <span class="menu-ext">.txt</span></span>
              <span class="menu-desc">去除格式，适合阅读与粘贴</span>
            </span>
          </DropdownMenu.Item>

          {#if article.isOwner}
            <DropdownMenu.Separator class="menu-sep" />
            <DropdownMenu.Item
              class="menu-item menu-item-row"
              disabled={patchPending}
              onSelect={onToggleLock}
            >
              {#if article.locked}
                <Lock size={15} strokeWidth={2.1} />
                <span class="menu-title">解除锁定</span>
                <span class="menu-state">仅成员可编辑</span>
              {:else}
                <LockOpen size={15} strokeWidth={1.9} />
                <span class="menu-title">锁定编辑</span>
                <span class="menu-state">新访客只读</span>
              {/if}
            </DropdownMenu.Item>
            <DropdownMenu.Item class="menu-item menu-item-row" onSelect={onOpenSettings}>
              {#if article.visibility === "private"}
                <LockKeyhole size={15} strokeWidth={1.9} />
                <span class="menu-title">文章设置</span>
                <span class="menu-state">私密</span>
              {:else}
                <Globe size={15} strokeWidth={1.9} />
                <span class="menu-title">文章设置</span>
                <span class="menu-state">公开</span>
              {/if}
            </DropdownMenu.Item>
            <DropdownMenu.Separator class="menu-sep" />
            <DropdownMenu.Item class="menu-item menu-item-row menu-danger" onSelect={onDelete}>
              <Trash2 size={15} strokeWidth={1.9} />
              <span class="menu-title">删除文章</span>
            </DropdownMenu.Item>
          {:else if article.locked}
            <DropdownMenu.Separator class="menu-sep" />
            <div class="menu-info"><Lock size={14} strokeWidth={2} /> 文章已锁定 · 当前只读</div>
          {/if}
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  </div>
</header>
