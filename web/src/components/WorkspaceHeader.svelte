<script>
  import { onMount, onDestroy } from "svelte";
  import {
    ArrowLeft,
    ChevronLeft,
    ChevronRight,
    Copy,
    Crown,
    Download,
    Ellipsis,
    FileCode2,
    FileText,
    Globe,
    History,
    Languages,
    List,
    Lock,
    LockKeyhole,
    LockOpen,
    Maximize2,
    MessageSquare,
    Moon,
    Plus,
    Sun,
    Trash2,
    User,
    Users,
  } from "lucide-svelte";
  import { DropdownMenu } from "bits-ui";
  import BrandMark from "./BrandMark.svelte";
  import ThemeToggle from "./ThemeToggle.svelte";
  import { currentLanguage, setLanguage } from "../lib/site.svelte.js";
  import { t } from "../lib/i18n.svelte.js";
  import { themeState, toggleHighContrast, toggleTheme } from "../lib/theme.svelte.js";
  import { acquireBackGuard, releaseBackGuard } from "../lib/backstack.js";

  function toggleLanguage() {
    setLanguage(currentLanguage() === "en" ? "zh" : "en");
  }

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
    onFind,
    onFocusMode,
    onOpenComments,
    onOpenHistory,
    onOutline,
    onBack,
    showOutline = false,
    headerStuck = false,
    commentsCount = 0,
    mobileCommentsCount = 0,
    commentPulse = false,
    onOpenMembers,
    pendingRequestsCount = 0,
  } = $props();

  let pathBlockEl = $state(null);
  let menuOpen = $state(false);
  let downloadOpen = $state(false);
  let mobileDownloadOpen = $state(false);
  let isMobile = $state(false);
  let mobileQuery = null;

  function handleMobileChange(event) {
    isMobile = !!event.matches;
  }

  onMount(() => {
    mobileQuery = window.matchMedia("(max-width: 720px)");
    isMobile = mobileQuery.matches;
    mobileQuery.addEventListener("change", handleMobileChange);
  });

  onDestroy(() => {
    mobileQuery?.removeEventListener("change", handleMobileChange);
  });

  $effect(() => {
    if (!menuOpen) {
      downloadOpen = false;
      mobileDownloadOpen = false;
    }
  });

  $effect(() => {
    let close = null;
    if (menuOpen && isMobile && mobileDownloadOpen) {
      close = () => {
        mobileDownloadOpen = false;
      };
    } else if (menuOpen) {
      close = () => {
        menuOpen = false;
      };
    }
    if (!close) return;
    const id = acquireBackGuard(close);
    return () => releaseBackGuard(id);
  });

  let menuCommentCount = $derived(mobileCommentsCount || commentsCount);

  function selectDownload(format) {
    downloadOpen = false;
    mobileDownloadOpen = false;
    menuOpen = false;
    onDownload?.(format);
  }

  const liveState = $derived(
    transport.mode === "ws" && transport.synced
      ? "live"
      : transport.mode === "sse"
        ? "fallback"
        : "connecting",
  );
  const liveLabel = $derived.by(() => {
    const count = online > 0 ? online : 1;
    if (liveState === "live") return t("实时 · {count}", { count });
    if (liveState === "fallback") return t("只读同步 · {count}", { count });
    return t("连接中…");
  });
  const liveTitle = $derived.by(() => {
    if (liveState === "live") return t("WebSocket 实时协作已连接");
    if (liveState === "fallback") return t("WebSocket 暂不可用，正在通过 SSE 只读同步并自动重连");
    return t("正在连接实时协作…");
  });

  function goMain(event) {
    event.preventDefault();
    navigate("/main");
  }

  function goBack() {
    const from = window.history.state?.from;
    const here = window.location.pathname;
    if (typeof from === "string" && from.startsWith("/") && from !== here && window.history.length > 1) {
      window.history.back();
      return;
    }
    navigate("/library");
  }
</script>

{#snippet downloadItems()}
  <DropdownMenu.Item class="menu-item" onSelect={() => selectDownload("md")}>
    <span class="menu-icon"><FileCode2 size={17} strokeWidth={1.9} /></span>
    <span class="menu-copy">
      <span class="menu-title">{t("下载 Markdown")} <span class="menu-ext">.md</span></span>
      <span class="menu-desc">{t("保留标题、加粗、剧透、代码块等格式语法")}</span>
    </span>
  </DropdownMenu.Item>
  <DropdownMenu.Item class="menu-item" onSelect={() => selectDownload("txt")}>
    <span class="menu-icon"><FileText size={17} strokeWidth={1.9} /></span>
    <span class="menu-copy">
      <span class="menu-title">{t("下载纯文本")} <span class="menu-ext">.txt</span></span>
      <span class="menu-desc">{t("去除格式，适合阅读与粘贴")}</span>
    </span>
  </DropdownMenu.Item>
  <DropdownMenu.Item class="menu-item" onSelect={() => selectDownload("html")}>
    <span class="menu-icon"><Globe size={17} strokeWidth={1.9} /></span>
    <span class="menu-copy">
      <span class="menu-title">{t("导出网页")} <span class="menu-ext">.html</span></span>
      <span class="menu-desc">{t("带排版的独立 HTML 文档")}</span>
    </span>
  </DropdownMenu.Item>
  <DropdownMenu.Item class="menu-item" onSelect={() => selectDownload("pdf")}>
    <span class="menu-icon"><FileText size={17} strokeWidth={1.9} /></span>
    <span class="menu-copy">
      <span class="menu-title">{t("打印 / PDF 视图")}</span>
      <span class="menu-desc">{t("在新标签页打开打印友好的页面，可另存为 PDF")}</span>
    </span>
  </DropdownMenu.Item>
  <DropdownMenu.Item class="menu-item" onSelect={() => selectDownload("zip")}>
    <span class="menu-icon"><FileCode2 size={17} strokeWidth={1.9} /></span>
    <span class="menu-copy">
      <span class="menu-title">{t("打包下载")} <span class="menu-ext">.zip</span></span>
      <span class="menu-desc">{t("Markdown 与文中引用的图片")}</span>
    </span>
  </DropdownMenu.Item>
{/snippet}

<header class={["site-header", { "is-stuck": headerStuck }]}>
  <div class="header-left">
    <button
      class="icon-btn mobile-back-btn"
      type="button"
      aria-label={t("返回上一页")}
      title={t("返回上一页")}
      onclick={onBack ?? goBack}
    >
      <ArrowLeft size={17} strokeWidth={2.2} />
    </button>
    <div class="path-block" bind:this={pathBlockEl}>
      <div class="path-row">
        <a class="header-brand" href="/main" onclick={goMain} aria-label={t("Coskrib 首页")}>
          <BrandMark word={false} />
        </a>
        <h1 class="path-title" title={`/${slug}`}>
          <span class="path-slash">/</span><span class="path-slug">{slug}</span>
        </h1>
      </div>
    </div>
  </div>

  <div class="header-actions">
    {#if mobileCommentsCount > 0}
      <button
        class="mobile-comment-btn"
        type="button"
        aria-label={t("打开评论面板")}
        title={t("打开评论面板")}
        onclick={onOpenComments}
      >
        <MessageSquare size={16} strokeWidth={2.05} />
        {#key commentPulse}
          <span class={["mobile-comment-count", { "is-pulsing": commentPulse > 0 }]}>{mobileCommentsCount}</span>
        {/key}
      </button>
    {/if}
    <span class="chip chip-live live-{liveState}" title={liveTitle}>
      <span class="live-dot" aria-hidden="true"></span>
      <span class="chip-label">{liveLabel}</span>
    </span>

    {#if article.ownerless}
      <button class="chip chip-btn chip-claim" type="button" onclick={onClaim} title={t("认领这篇文档的 Owner 权限")}>
        <Crown size={14} strokeWidth={2} />
        <span class="chip-label">{t("认领 Owner")}</span>
      </button>
    {/if}

    {#if showOutline}
      <button
        class="chip chip-btn outline-chip"
        type="button"
        aria-label={t("打开大纲")}
        title={t("打开文档大纲")}
        onclick={(event) => {
          event.stopPropagation();
          onOutline?.();
        }}
      >
        <List size={14} strokeWidth={2.1} />
        <span class="chip-label">{t("大纲")}</span>
      </button>
    {/if}

    <button class="chip chip-btn chip-comments" type="button" onclick={onOpenComments} title={t("打开评论面板")}>
      <MessageSquare size={14} strokeWidth={2} />
      <span class="chip-label">{commentsCount > 0 ? t("评论 · {count}", { count: commentsCount }) : t("评论")}</span>
    </button>

    <button class="icon-btn header-copy-btn" type="button" aria-label={t("复制链接")} title={t("复制文章链接")} onclick={onCopyLink}>
      <Copy size={15} strokeWidth={2} />
    </button>

    <ThemeToggle />

    <button class="btn btn-ink btn-sm new-btn" type="button" onclick={() => navigate("/new")}>
      <Plus size={15} strokeWidth={2.4} />
      <span class="btn-label">{t("新建")}</span>
    </button>

    <DropdownMenu.Root bind:open={menuOpen}>
      <DropdownMenu.Trigger class="icon-btn more-trigger" aria-label={t("更多操作")} title={t("更多操作：下载、锁定与文章设置")}>
        <Ellipsis size={18} strokeWidth={2} />
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content
          class={["menu-content", "menu-content-actions", { "has-submenu-open": !isMobile && downloadOpen }]}
          sideOffset={8}
          align="end"
        >
          {#if isMobile && mobileDownloadOpen}
            <div class="menu-download-panel" role="group" aria-label={t("下载")}>
              <div class="menu-download-head">
                <button
                  class="menu-back-btn"
                  type="button"
                  aria-label={t("返回下载菜单")}
                  onclick={() => (mobileDownloadOpen = false)}
                >
                  <ChevronLeft size={16} strokeWidth={2.2} />
                  <span>{t("下载")}</span>
                </button>
              </div>
              {@render downloadItems()}
            </div>
          {:else}
          <DropdownMenu.Item class="menu-item menu-item-row menu-mobile-only" onSelect={onOpenComments}>
            <MessageSquare size={15} strokeWidth={1.9} />
            <span class="menu-title">{t("评论")}</span>
            {#if menuCommentCount > 0}<span class="menu-state">{menuCommentCount}</span>{/if}
          </DropdownMenu.Item>
          {#if showOutline}
            <DropdownMenu.Item class="menu-item menu-item-row menu-mobile-only" onSelect={onOutline}>
              <List size={15} strokeWidth={1.9} />
              <span class="menu-title">{t("大纲")}</span>
            </DropdownMenu.Item>
          {/if}
          {#if article.ownerless}
            <DropdownMenu.Item class="menu-item menu-item-row menu-mobile-only" onSelect={onClaim}>
              <Crown size={15} strokeWidth={1.9} />
              <span class="menu-title">{t("认领 Owner")}</span>
            </DropdownMenu.Item>
          {/if}
          <DropdownMenu.Item class="menu-item menu-item-row menu-mobile-only" onSelect={onCopyLink}>
            <Copy size={15} strokeWidth={1.9} />
            <span class="menu-title">{t("复制链接")}</span>
          </DropdownMenu.Item>
          <DropdownMenu.Item class="menu-item menu-item-row menu-mobile-only" onSelect={toggleTheme}>
            {#if themeState.value === "dark"}
              <Sun size={15} strokeWidth={1.9} />
            {:else}
              <Moon size={15} strokeWidth={1.9} />
            {/if}
            <span class="menu-title">{t("切换深浅主题")}</span>
          </DropdownMenu.Item>
          <DropdownMenu.Item class="menu-item menu-item-row menu-mobile-only" onSelect={() => navigate("/new")}>
            <Plus size={15} strokeWidth={1.9} />
            <span class="menu-title">{t("新建")}</span>
          </DropdownMenu.Item>
          <DropdownMenu.Item class="menu-item menu-item-row menu-mobile-only" onSelect={() => navigate("/privacy")}>
            <Globe size={15} strokeWidth={1.9} />
            <span class="menu-title">{t("隐私说明")}</span>
          </DropdownMenu.Item>
          <DropdownMenu.Separator class="menu-sep menu-mobile-only" />
          <DropdownMenu.Item class="menu-item menu-item-row" onSelect={onFocusMode}>
            <Maximize2 size={15} strokeWidth={1.9} />
            <span class="menu-title">{t("专注模式")}</span>
            <span class="menu-state">{t("Esc 退出")}</span>
          </DropdownMenu.Item>
          <DropdownMenu.Item class="menu-item menu-item-row" onSelect={toggleHighContrast}>
            <Maximize2 size={15} strokeWidth={1.9} />
            <span class="menu-title">{t("高对比度")}</span>
            <span class="menu-state">{themeState.highContrast ? t("开") : t("关")}</span>
          </DropdownMenu.Item>
          <DropdownMenu.Item class="menu-item menu-item-row" onSelect={toggleLanguage}>
            <Languages size={15} strokeWidth={1.9} />
            <span class="menu-title">{t("界面语言")}</span>
            <span class="menu-state">{currentLanguage() === "en" ? "中文" : "English"}</span>
          </DropdownMenu.Item>
          <DropdownMenu.Item class="menu-item menu-item-row" onSelect={() => navigate("/me")}>
            <User size={15} strokeWidth={1.9} />
            <span class="menu-title">{t("个人设置")}</span>
          </DropdownMenu.Item>

          <DropdownMenu.Separator class="menu-sep" />

          {#if isMobile}
            <button
              class={["menu-item menu-item-row menu-sub-trigger", { open: mobileDownloadOpen }]}
              type="button"
              aria-haspopup="menu"
              aria-expanded={mobileDownloadOpen}
              onclick={() => (mobileDownloadOpen = true)}
            >
              <Download size={15} strokeWidth={1.9} />
              <span class="menu-copy">
                <span class="menu-title">{t("下载")}</span>
                <span class="menu-desc">{t("Markdown / 纯文本 / 网页 / PDF / ZIP")}</span>
              </span>
              <ChevronRight class="menu-chevron" size={15} strokeWidth={2} />
            </button>
          {:else}
            <DropdownMenu.Sub bind:open={downloadOpen}>
              <DropdownMenu.SubTrigger class="menu-item menu-item-row menu-sub-trigger">
                <Download size={15} strokeWidth={1.9} />
                <span class="menu-copy">
                  <span class="menu-title">{t("下载")}</span>
                  <span class="menu-desc">{t("Markdown / 纯文本 / 网页 / PDF / ZIP")}</span>
                </span>
                <ChevronRight class="menu-chevron" size={15} strokeWidth={2} />
              </DropdownMenu.SubTrigger>
              <DropdownMenu.SubContent
                class="menu-content menu-content-actions menu-download-submenu"
                side="right"
                align="start"
                sideOffset={10}
                collisionPadding={8}
              >
                {@render downloadItems()}
              </DropdownMenu.SubContent>
            </DropdownMenu.Sub>
          {/if}

          {#if article.isOwner}
            <DropdownMenu.Separator class="menu-sep" />
            <DropdownMenu.Item
              class="menu-item menu-item-row"
              disabled={patchPending}
              onSelect={onToggleLock}
            >
              {#if article.locked}
                <Lock size={15} strokeWidth={2.1} />
                <span class="menu-title">{t("解除锁定")}</span>
                <span class="menu-state">{t("仅成员可编辑")}</span>
              {:else}
                <LockOpen size={15} strokeWidth={1.9} />
                <span class="menu-title">{t("锁定编辑")}</span>
                <span class="menu-state">{t("新访客只读")}</span>
              {/if}
            </DropdownMenu.Item>
            <DropdownMenu.Item class="menu-item menu-item-row" onSelect={onOpenMembers}>
              <Users size={15} strokeWidth={1.9} />
              <span class="menu-title">{t("成员管理")}</span>
              {#if pendingRequestsCount > 0}
                <span class="menu-badge">{pendingRequestsCount}</span>
              {:else}
                <span class="menu-state">{t("成员 / 封禁")}</span>
              {/if}
            </DropdownMenu.Item>
            <DropdownMenu.Item class="menu-item menu-item-row" onSelect={onOpenSettings}>
              {#if article.visibility === "private"}
                <LockKeyhole size={15} strokeWidth={1.9} />
                <span class="menu-title">{t("文章设置")}</span>
                <span class="menu-state">{t("私密")}</span>
              {:else}
                <Globe size={15} strokeWidth={1.9} />
                <span class="menu-title">{t("文章设置")}</span>
                <span class="menu-state">{t("公开")}</span>
              {/if}
            </DropdownMenu.Item>
            <DropdownMenu.Item class="menu-item menu-item-row" onSelect={onOpenHistory}>
              <History size={15} strokeWidth={1.9} />
              <span class="menu-title">{t("历史版本")}</span>
              <span class="menu-state">{t("快照 / 回滚")}</span>
            </DropdownMenu.Item>
            <DropdownMenu.Separator class="menu-sep" />
            <DropdownMenu.Item class="menu-item menu-item-row menu-danger" onSelect={onDelete}>
              <Trash2 size={15} strokeWidth={1.9} />
              <span class="menu-title">{t("删除文章")}</span>
            </DropdownMenu.Item>
          {:else if article.locked}
            <DropdownMenu.Separator class="menu-sep" />
            <div class="menu-info"><Lock size={14} strokeWidth={2} /> {t("文章已锁定 · 当前只读")}</div>
          {/if}
          {/if}
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  </div>
</header>
