<script>
  import { onMount, onDestroy, untrack } from "svelte";
  import {
    Check,
    ImagePlus,
    LoaderCircle,
    LockKeyhole,
    Maximize2,
    WifiOff,
  } from "lucide-svelte";
  import { api, ApiError, isAuthOrGateError } from "../lib/api.js";
  import { anonColor, copyText, truncateText } from "../lib/format.js";
  import { APP_VERSION_LABEL } from "../lib/version.js";
  import { toast } from "../lib/toast.svelte.js";
  import { CollabEditor } from "../lib/editor/CollabEditor.js";
  import { CollabProvider } from "../lib/realtime.js";
  import WorkspaceHeader from "./WorkspaceHeader.svelte";
  import EditorToolbar from "./EditorToolbar.svelte";
  import Outline from "./Outline.svelte";
  import Lightbox from "./Lightbox.svelte";
  import LinkDialog from "./LinkDialog.svelte";
  import SettingsDialog from "./SettingsDialog.svelte";
  import DeleteArticleDialog from "./DeleteArticleDialog.svelte";

  let { slug, me, initial, navigate, onAccessRevoked, onArticleDeleted } = $props();

  const ALLOWED_IMAGE_TYPES = ["image/png", "image/jpeg", "image/gif", "image/webp"];
  const MAX_IMAGE_BYTES = 8 * 1024 * 1024;

  let article = $state(untrack(() => ({ ...initial.article })));
  let online = $state(0);
  let transport = $state({ mode: "connecting", synced: false });
  let toolbar = $state({
    marks: {},
    block: "paragraph",
    headings: [],
    canUndo: false,
    canRedo: false,
    linkHref: null,
    docEmpty: true,
    charCount: 0,
  });
  let activeHeading = $state(0);
  let awarenessUsers = $state([]);
  let uploadCount = $state(0);
  let uploadName = $state("");
  let saveState = $state("saved");
  let patchPending = $state(false);
  let claimPending = false;
  let lightbox = $state(null);
  let linkDialog = $state({ open: false, href: "", active: false, hasSelection: false });
  let settingsOpen = $state(false);
  let deleteOpen = $state(false);
  let contextMenu = $state({ open: false, x: 0, y: 0, onImage: false, image: null });
  let editorHost = $state(null);
  let fileInput = $state(null);

  let editor = null;
  let provider = null;
  let ydoc = null;
  let awareness = null;
  let alive = true;
  let navigatingAway = false;
  let snapshotTimer = null;
  let typingTimer = null;
  let idleTimer = null;
  let sseRefreshTimer = null;
  let refreshInFlight = null;
  let refreshQueued = false;
  let outlineSpyFrame = 0;

  const editable = $derived(article.canEdit && transport.mode === "ws" && transport.synced);
  const isReadOnly = $derived(!article.canEdit);
  const showFallbackNotice = $derived(article.canEdit && transport.mode === "sse");
  const uploading = $derived(uploadCount > 0);

  const saveLabel = $derived.by(() => {
    if (uploadCount > 0) return uploadName ? `正在上传 ${truncateText(uploadName, 26)}…` : "正在上传图片…";
    if (!article.canEdit) return "只读模式 · 内容实时同步";
    if (transport.mode === "sse") return "只读同步中 · 正在重连实时编辑";
    if (!(transport.mode === "ws" && transport.synced)) return "正在连接实时编辑…";
    if (saveState === "saving") return "正在保存…";
    return "已自动保存 · 实时同步";
  });

  $effect(() => {
    const value = editable;
    editor?.setEditable(value);
    if (!value) closeContextMenu();
  });

  // Keep the outline highlighting in sync when headings are added/removed.
  $effect(() => {
    const headings = toolbar.headings || [];
    if (activeHeading >= headings.length) {
      activeHeading = Math.max(0, headings.length - 1);
    }
    if (headings.length > 0) scheduleOutlineSpy();
  });

  function updateActiveHeading() {
    if (!alive || !editorHost) return;
    const headings = toolbar.headings || [];
    if (headings.length === 0) return;
    const elements = editorHost.querySelectorAll(".ProseMirror h1, .ProseMirror h2, .ProseMirror h3");
    if (elements.length === 0) return;
    const threshold = 180;
    let active = 0;
    for (let index = 0; index < elements.length; index += 1) {
      if (elements[index].getBoundingClientRect().top <= threshold) active = index;
      else break;
    }
    const doc = document.documentElement;
    // Only force the last heading when the page is actually scrollable and
    // the reader has reached the bottom; short documents fit in one screen.
    if (doc.scrollHeight > window.innerHeight + 24 && window.innerHeight + window.scrollY >= doc.scrollHeight - 4) {
      active = elements.length - 1;
    }
    activeHeading = Math.max(0, Math.min(active, headings.length - 1));
  }

  function scheduleOutlineSpy() {
    if (outlineSpyFrame) return;
    outlineSpyFrame = requestAnimationFrame(() => {
      outlineSpyFrame = 0;
      updateActiveHeading();
    });
  }

  function handleOutlineSelect(index) {
    activeHeading = index;
    editor?.scrollToHeading(index);
  }

  function closeContextMenu() {
    if (contextMenu.open) contextMenu.open = false;
  }

  function handleToolbarChange(next) {
    toolbar = next;
  }

  function flushSnapshot() {
    if (!editor || !provider) return;
    const snapshot = editor.serialize();
    const sent = provider.sendSnapshot(snapshot.markdown, snapshot.text);
    if (sent) saveState = "saved";
  }

  function scheduleSnapshot(delay = 420) {
    if (snapshotTimer) clearTimeout(snapshotTimer);
    saveState = "saving";
    snapshotTimer = setTimeout(() => {
      snapshotTimer = null;
      flushSnapshot();
    }, delay);
  }

  function markTyping() {
    if (!editor || !editable) return;
    editor.setTyping(true);
    editor.setIdle(false);
    if (typingTimer) clearTimeout(typingTimer);
    if (idleTimer) clearTimeout(idleTimer);
    typingTimer = setTimeout(() => {
      typingTimer = null;
      editor?.setTyping(false);
    }, 1400);
    // After 5 seconds without input, remote clients fade this Anon name to
    // semi-transparent while keeping the cursor label visible.
    idleTimer = setTimeout(() => {
      idleTimer = null;
      editor?.setIdle(true);
    }, 5000);
  }

  function handleLocalChange() {
    if (!alive) return;
    markTyping();
    scheduleSnapshot(420);
  }

  function handleAwarenessChange() {
    if (!alive || !awareness || !ydoc) return;
    const states = awareness.getStates();
    const list = [];
    states.forEach((state, clientId) => {
      if (!state || !state.user || !state.user.name) return;
      list.push({
        clientId,
        name: state.user.name,
        color: state.user.color || "#B84A2B",
        typing: !!state.typing,
        idle: state.idle !== false,
        isSelf: clientId === ydoc.clientID,
      });
    });
    awarenessUsers = list;
    // Keep existing remote cursor labels in sync with the 5-second idle flag
    // (cursor widgets are owned by y-prosemirror and may not be recreated on
    // every awareness field change).
    if (editorHost) {
      editorHost.querySelectorAll(".remote-cursor[data-client-id]").forEach((node) => {
        const id = Number(node.dataset.clientId);
        const state = states.get(id);
        node.classList.toggle("is-idle", !state || state.idle !== false);
      });
    }
  }

  function handleRevoked() {
    if (navigatingAway) return;
    navigatingAway = true;
    provider?.close();
    article = { ...article, canEdit: false };
    onAccessRevoked?.();
  }

  function handleDeleted(message) {
    if (navigatingAway) return;
    navigatingAway = true;
    settingsOpen = false;
    deleteOpen = false;
    toast.info(message);
    onArticleDeleted?.();
  }

  async function refreshArticle({ silent = true } = {}) {
    if (!alive || navigatingAway) return;
    if (refreshInFlight) {
      refreshQueued = true;
      return refreshInFlight;
    }
    refreshInFlight = (async () => {
      try {
        const next = await api.fetchArticle(slug);
        if (!alive || navigatingAway) return;
        article = next.article;
        provider?.setCanEdit(next.article.canEdit);
      } catch (err) {
        if (!alive || navigatingAway) return;
        if (err instanceof ApiError && (err.code === "password_required" || err.code === "identity_required")) {
          handleRevoked();
        } else if (err instanceof ApiError && err.code === "not_found") {
          handleDeleted("这篇文章已不存在");
        } else if (!silent) {
          toast.error(err?.message || "刷新文档状态失败");
        }
      } finally {
        refreshInFlight = null;
        if (refreshQueued && alive && !navigatingAway) {
          refreshQueued = false;
          queueMicrotask(() => refreshArticle({ silent: true }));
        }
      }
    })();
    return refreshInFlight;
  }

  function scheduleSseCheck() {
    if (sseRefreshTimer) clearTimeout(sseRefreshTimer);
    sseRefreshTimer = setTimeout(() => {
      sseRefreshTimer = null;
      refreshArticle({ silent: true });
    }, 350);
  }

  function handleProviderMode({ mode, synced, reconnected }) {
    if (!alive) return;
    transport = { mode, synced };
    if (mode === "ws" && synced) {
      scheduleSnapshot(80);
      if (reconnected) refreshArticle({ silent: true });
    }
  }

  function handleProviderError(event) {
    if (!alive) return;
    if (isAuthOrGateError(event)) {
      refreshArticle({ silent: true });
      return;
    }
    if (event.code === "snapshot_too_large") {
      toast.error("文档内容超出保存上限（25 万字符），导出与 SEO 快照暂未更新");
    } else if (event.code === "snapshot_failed") {
      toast.error("文档快照保存失败，请检查网络后重试");
    } else if (event.code === "sync_failed") {
      toast.error(event.message || "无法应用服务器文档状态");
    }
  }

  // -------------------------------------------------------------------------
  // Header actions
  // -------------------------------------------------------------------------

  async function handleToggleLock() {
    if (!article.isOwner || patchPending) return;
    const next = !article.locked;
    patchPending = true;
    try {
      await api.patchArticle(slug, { locked: next });
      await refreshArticle({ silent: true });
      toast.success(
        next ? "已锁定：新访客只读，现有成员继续编辑" : "已解锁：新访客现在可以加入编辑",
      );
    } catch (err) {
      if (err instanceof ApiError && err.code === "owner_only") {
        toast.error("只有 Owner 可以锁定文档");
      } else {
        toast.error(err?.message || "操作失败，请稍后重试");
      }
    } finally {
      patchPending = false;
    }
  }

  async function handleClaim() {
    if (claimPending) return;
    claimPending = true;
    try {
      await api.claimArticle(slug);
      await refreshArticle({ silent: true });
      toast.success(`你已成为 /${slug} 的 Owner`);
    } catch (err) {
      if (err instanceof ApiError && err.code === "already_owned") {
        await refreshArticle({ silent: true });
        toast.info("这篇文档已经被其他人认领了");
      } else {
        toast.error(err?.message || "认领失败，请稍后重试");
      }
    } finally {
      claimPending = false;
    }
  }

  async function handleDownload(format) {
    if (saveState === "saving" && editable) {
      flushSnapshot();
      await new Promise((resolve) => setTimeout(resolve, 140));
    }
    const link = document.createElement("a");
    link.href = api.exportUrl(slug, format);
    link.rel = "noopener";
    document.body.appendChild(link);
    link.click();
    link.remove();
  }

  async function handleCopyLink() {
    const ok = await copyText(`${window.location.origin}/${slug}`);
    if (ok) toast.success("链接已复制");
    else toast.error("复制失败，请手动复制地址栏链接");
  }

  function handleSettingsChanged() {
    return refreshArticle({ silent: true });
  }

  function handleDialogDeleted() {
    deleteOpen = false;
    handleDeleted("文章已删除");
  }

  // -------------------------------------------------------------------------
  // Images: toolbar button, right-click menu, paste, drop
  // -------------------------------------------------------------------------

  function openImagePicker() {
    if (!editable) {
      toast.info("当前是只读状态，暂时不能插入图片");
      return;
    }
    if (!fileInput) return;
    fileInput.value = "";
    fileInput.click();
  }

  function handleFileInput(event) {
    const files = Array.from(event.currentTarget.files || []);
    event.currentTarget.value = "";
    handleFiles(files);
  }

  async function handleFiles(fileList) {
    const files = Array.from(fileList || []);
    const images = files.filter((file) => file.type.startsWith("image/"));
    if (images.length === 0) return;
    if (!editor || !editable) {
      toast.info("当前是只读状态，暂时不能插入图片");
      return;
    }
    let uploadedAny = false;
    for (const file of images) {
      if (!ALLOWED_IMAGE_TYPES.includes(file.type)) {
        toast.error(`${file.name || "图片"}：仅支持 PNG、JPG、GIF、WebP`);
        continue;
      }
      if (file.size > MAX_IMAGE_BYTES) {
        toast.error(`${file.name || "图片"}：超过 8 MB 上限`);
        continue;
      }
      uploadCount += 1;
      uploadName = file.name || "图片";
      try {
        const attachment = await api.uploadAttachment(slug, file);
        if (!alive || !editor) break;
        if (!editable) {
          toast.info("文档权限已变化，图片未插入");
          continue;
        }
        editor.insertImage(attachment);
        uploadedAny = true;
      } catch (err) {
        if (err instanceof ApiError && isAuthOrGateError(err)) {
          toast.error("权限已变化，图片未上传");
          refreshArticle({ silent: true });
        } else {
          toast.error(`图片上传失败：${err?.message || "请重试"}`);
        }
      } finally {
        uploadCount = Math.max(0, uploadCount - 1);
        if (uploadCount === 0) uploadName = "";
      }
    }
    if (uploadedAny && alive) editor?.focus();
  }

  function handleContextMenu(event) {
    if (!editable) return;
    event.preventDefault();
    editor?.moveSelectionNearCoords(event.clientX, event.clientY);
    const imageEl = event.target instanceof Element ? event.target.closest(".doc-image") : null;
    let image = null;
    if (imageEl) {
      const img = imageEl.querySelector("img");
      image = {
        url: imageEl.dataset.src || img?.src || "",
        filename: imageEl.dataset.filename || img?.alt || "图片",
        attachmentId: imageEl.dataset.attachmentId || "",
        width: img?.naturalWidth || 0,
        height: img?.naturalHeight || 0,
      };
    }
    const width = 236;
    const height = image ? 168 : 118;
    contextMenu = {
      open: true,
      x: Math.max(8, Math.min(event.clientX, window.innerWidth - width - 8)),
      y: Math.max(8, Math.min(event.clientY, window.innerHeight - height - 8)),
      onImage: !!image,
      image,
    };
  }

  function handleWindowClick() {
    closeContextMenu();
  }

  function handleWindowKeydown(event) {
    if (event.key === "Escape") closeContextMenu();
  }

  function handleWindowScroll() {
    closeContextMenu();
    scheduleOutlineSpy();
  }

  function handleWindowResize() {
    closeContextMenu();
  }

  function handleOnline() {
    provider?.kick();
  }

  function handlePasteCapture(event) {
    const items = event.clipboardData?.items;
    if (!items) return;
    const files = [];
    for (const item of items) {
      if (item.kind === "file" && item.type.startsWith("image/")) {
        const file = item.getAsFile();
        if (file) files.push(file);
      }
    }
    if (files.length === 0) return;
    event.preventDefault();
    event.stopPropagation();
    closeContextMenu();
    handleFiles(files);
  }

  function handleDragOverCapture(event) {
    if (!editable) return;
    const types = event.dataTransfer?.types;
    if (!types) return;
    const hasFiles = Array.from(types).includes("Files");
    if (hasFiles) event.preventDefault();
  }

  function handleDropCapture(event) {
    const files = Array.from(event.dataTransfer?.files || []).filter((file) =>
      file.type.startsWith("image/"),
    );
    if (files.length === 0) return;
    if (!editable) return;
    event.preventDefault();
    event.stopPropagation();
    closeContextMenu();
    handleFiles(files);
  }

  // -------------------------------------------------------------------------
  // Link dialog
  // -------------------------------------------------------------------------

  function handleLinkRequest(info) {
    linkDialog = { open: true, href: info.href, active: info.active, hasSelection: info.hasSelection };
  }

  function closeLinkDialog() {
    linkDialog = { ...linkDialog, open: false };
    setTimeout(() => editor?.focus(), 0);
  }

  function handleLinkSubmit(url) {
    const ok = editor?.applyLink(url);
    if (ok) {
      linkDialog = { ...linkDialog, open: false };
    } else {
      toast.error("链接无效，请检查后重试");
    }
  }

  function handleLinkRemove() {
    editor?.removeLink();
    linkDialog = { ...linkDialog, open: false };
  }

  // -------------------------------------------------------------------------
  // Lifecycle
  // -------------------------------------------------------------------------

  onMount(() => {
    editor = new CollabEditor({
      mount: editorHost,
      slug,
      me,
      openLightbox: (image) => {
        lightbox = image;
      },
      onToolbarChange: handleToolbarChange,
      onLocalChange: handleLocalChange,
      onLinkRequest: handleLinkRequest,
    });
    ydoc = editor.ydoc;
    awareness = editor.awareness;

    awareness.on("change", handleAwarenessChange);
    handleAwarenessChange();

    provider = new CollabProvider({
      slug,
      ydoc,
      awareness,
      canEdit: article.canEdit,
      user: { anonName: me.anonName, color: anonColor(me.anonNumber) },
      handlers: {
        onMode: handleProviderMode,
        onPresence: (count) => {
          if (alive) online = count;
        },
        onArticleUpdated: () => {
          refreshArticle({ silent: true });
        },
        onAccessRevoked: handleRevoked,
        onArticleDeleted: () => handleDeleted("这篇文章已被 Owner 删除"),
        onSseError: scheduleSseCheck,
        onError: handleProviderError,
      },
    });
    provider.start();

    editorHost.addEventListener("contextmenu", handleContextMenu);
    editorHost.addEventListener("paste", handlePasteCapture, true);
    editorHost.addEventListener("drop", handleDropCapture, true);
    editorHost.addEventListener("dragover", handleDragOverCapture, true);
    window.addEventListener("click", handleWindowClick);
    window.addEventListener("keydown", handleWindowKeydown);
    window.addEventListener("scroll", handleWindowScroll, true);
    window.addEventListener("resize", handleWindowResize);
    window.addEventListener("online", handleOnline);
  });

  onDestroy(() => {
    alive = false;
    if (snapshotTimer) clearTimeout(snapshotTimer);
    if (typingTimer) clearTimeout(typingTimer);
    if (idleTimer) clearTimeout(idleTimer);
    if (sseRefreshTimer) clearTimeout(sseRefreshTimer);
    if (outlineSpyFrame) cancelAnimationFrame(outlineSpyFrame);

    if (editorHost) {
      editorHost.removeEventListener("contextmenu", handleContextMenu);
      editorHost.removeEventListener("paste", handlePasteCapture, true);
      editorHost.removeEventListener("drop", handleDropCapture, true);
      editorHost.removeEventListener("dragover", handleDragOverCapture, true);
    }
    window.removeEventListener("click", handleWindowClick);
    window.removeEventListener("keydown", handleWindowKeydown);
    window.removeEventListener("scroll", handleWindowScroll, true);
    window.removeEventListener("resize", handleWindowResize);
    window.removeEventListener("online", handleOnline);

    if (awareness) awareness.off("change", handleAwarenessChange);
    // Destroy the editor view before the provider: y-prosemirror's cursor
    // plugin removes its awareness listeners during view.destroy, so the
    // awareness cleanup in provider.close() cannot queue transactions for a
    // destroyed ProseMirror view.
    editor?.destroy();
    provider?.close();
    awareness?.destroy();
    ydoc?.destroy();
    editor = null;
    provider = null;
    awareness = null;
    ydoc = null;
  });
</script>

<div class="page-shell workspace-shell">
  <div class="ambient" aria-hidden="true"></div>

  <WorkspaceHeader
    {slug}
    {article}
    {online}
    {transport}
    {patchPending}
    {navigate}
    onToggleLock={handleToggleLock}
    onClaim={handleClaim}
    onOpenSettings={() => { settingsOpen = true; closeContextMenu(); }}
    onDownload={handleDownload}
    onCopyLink={handleCopyLink}
    onDelete={() => { settingsOpen = false; deleteOpen = true; }}
  />

  <main class="workspace-main">
    <div class={["workspace-grid", { "has-outline": (toolbar.headings?.length || 0) > 0 }]}>
      <section class="sheet editor-sheet" aria-label={`共享文档 /${slug}`}>
      <EditorToolbar
        {toolbar}
        disabled={!editable}
        uploading={uploading}
        users={awarenessUsers}
        {online}
        {editable}
        onUndo={() => editor?.undo()}
        onRedo={() => editor?.redo()}
        onFormat={(name) => editor?.toggleMark(name)}
        onBlock={(name) => editor?.toggleBlock(name)}
        onLink={() => editor?.requestLink()}
        onImage={openImagePicker}
      />

      {#if isReadOnly}
        <div class="mode-banner readonly" role="status">
          <span class="mode-icon"><LockKeyhole size={16} strokeWidth={2} /></span>
          <div class="mode-copy">
            <strong>已锁定 · 你目前是只读访客</strong>
            <span>已有成员和 Owner 仍可继续实时编辑；Owner 解锁后你就可以参与。仍可点击右上角下载当前内容。</span>
          </div>
        </div>
      {:else if showFallbackNotice}
        <div class="mode-banner fallback" role="status">
          <span class="mode-icon"><WifiOff size={16} strokeWidth={2} /></span>
          <div class="mode-copy">
            <strong>实时编辑连接中断 · 正在只读同步</strong>
            <span>已自动切换到 SSE 保持内容同步，并在后台重连 WebSocket；恢复后即可继续编辑。</span>
          </div>
        </div>
      {/if}

      <div class={["editor-body", { readonly: !editable }]}>
        <div class="editor-host" bind:this={editorHost}></div>
        {#if toolbar.docEmpty}
          <div class={["editor-placeholder", { readonly: !editable }]} aria-hidden="true">
            {#if editable}
              <p class="placeholder-title">开始写点什么…</p>
              <p class="placeholder-hint">
                支持 <code>**加粗**</code>、<code>*斜体*</code>、<code>||剧透||</code> 等 Markdown 快捷输入；右键或直接粘贴可插入图片。
              </p>
            {:else if article.canEdit}
              <p class="placeholder-title">正在同步文档…</p>
              <p class="placeholder-hint">连接建立后就可以直接开始编辑。</p>
            {:else}
              <p class="placeholder-title">文档还是空的</p>
              <p class="placeholder-hint">等待成员写下第一行。</p>
            {/if}
          </div>
        {/if}
      </div>

      <footer class="editor-footer">
        <div class={["save-state", { saving: saveState === "saving", readonly: !editable }]}>
          {#if uploading}
            <LoaderCircle size={14} strokeWidth={2.2} class="spin" />
          {:else if !article.canEdit}
            <LockKeyhole size={14} strokeWidth={2} />
          {:else if transport.mode === "sse" || !(transport.mode === "ws" && transport.synced)}
            <WifiOff size={14} strokeWidth={2} />
          {:else if saveState === "saving"}
            <LoaderCircle size={14} strokeWidth={2.2} class="spin" />
          {:else}
            <Check size={14} strokeWidth={2.4} />
          {/if}
          <span>{saveLabel}</span>
        </div>
        <div class="editor-meta">
          <span>{toolbar.charCount} 字符</span>
          <span class="meta-dot" aria-hidden="true">·</span>
          <span class="meta-tip">右键上传图片</span>
          <span class="app-version" title="Writer 版本">{APP_VERSION_LABEL}</span>
        </div>
      </footer>
      </section>

      {#if (toolbar.headings?.length || 0) > 0}
        <Outline headings={toolbar.headings} activeIndex={activeHeading} onSelect={handleOutlineSelect} />
      {/if}
    </div>
  </main>

  {#if contextMenu.open}
    <div
      class="ctx-menu"
      role="menu"
      tabindex="-1"
      style:left={`${contextMenu.x}px`}
      style:top={`${contextMenu.y}px`}
      oncontextmenu={(event) => event.preventDefault()}
    >
      {#if contextMenu.onImage && contextMenu.image}
        <button
          class="ctx-item"
          type="button"
          role="menuitem"
          onclick={() => {
            const image = contextMenu.image;
            closeContextMenu();
            lightbox = image;
          }}
        >
          <Maximize2 size={16} strokeWidth={2} />
          <span>查看大图</span>
        </button>
      {/if}
      <button
        class="ctx-item"
        type="button"
        role="menuitem"
        onclick={() => {
          closeContextMenu();
          openImagePicker();
        }}
      >
        <ImagePlus size={16} strokeWidth={2} />
        <span>上传图片…</span>
        <span class="ctx-kbd">右键</span>
      </button>
      <p class="ctx-hint">PNG / JPG / GIF / WebP · 最大 8 MB</p>
    </div>
  {/if}

  <input
    bind:this={fileInput}
    class="sr-only"
    type="file"
    accept="image/png,image/jpeg,image/gif,image/webp"
    multiple
    tabindex="-1"
    aria-hidden="true"
    onchange={handleFileInput}
  />

  <Lightbox image={lightbox} onClose={() => (lightbox = null)} />

  <LinkDialog
    open={linkDialog.open}
    href={linkDialog.href}
    active={linkDialog.active}
    hasSelection={linkDialog.hasSelection}
    onClose={closeLinkDialog}
    onSubmit={handleLinkSubmit}
    onRemove={handleLinkRemove}
  />

  <SettingsDialog
    open={settingsOpen}
    {slug}
    {article}
    onClose={() => (settingsOpen = false)}
    onChanged={handleSettingsChanged}
    onRequestDelete={() => {
      settingsOpen = false;
      deleteOpen = true;
    }}
  />

  <DeleteArticleDialog
    open={deleteOpen}
    {slug}
    onClose={() => (deleteOpen = false)}
    onDeleted={handleDialogDeleted}
  />
</div>
