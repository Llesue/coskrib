<script>
  import { onMount, onDestroy, untrack } from "svelte";
  import {
    Bold,
    Check,
    ChevronDown,
    ChevronUp,
    Copy,
    ExternalLink,
    FileText,
    ImagePlus,
    Italic,
    Link2,
    LoaderCircle,
    LockKeyhole,
    Maximize2,
    Pencil,
    Redo2,
    Search,
    Strikethrough,
    Underline,
    Undo2,
    Unlink,
    WifiOff,
    X,
    UserPlus,
  } from "lucide-svelte";
  import { api, ApiError, isAuthOrGateError } from "../lib/api.js";
  import { currentLanguage } from "../lib/site.svelte.js";
  import { anonColor, copyText, slugifyHeading, truncateText } from "../lib/format.js";
  import { APP_VERSION_LABEL } from "../lib/version.js";
  import { toast } from "../lib/toast.svelte.js";
  import { t } from "../lib/i18n.svelte.js";
  import { CollabEditor } from "../lib/editor/CollabEditor.js";
  import { looksLikeMarkdown } from "../lib/editor/markdownImport.js";
  import { CollabProvider } from "../lib/realtime.js";
  import WorkspaceHeader from "./WorkspaceHeader.svelte";
  import EditorToolbar from "./EditorToolbar.svelte";
  import Outline from "./Outline.svelte";
  import Lightbox from "./Lightbox.svelte";
  import LinkDialog from "./LinkDialog.svelte";
  import SettingsDialog from "./SettingsDialog.svelte";
  import DeleteArticleDialog from "./DeleteArticleDialog.svelte";
  import CommentsPanel from "./CommentsPanel.svelte";
  import HistoryDialog from "./HistoryDialog.svelte";
  import MembersDialog from "./MembersDialog.svelte";
  import { acquireBackGuard, releaseBackGuard } from "../lib/backstack.js";

  let { slug, me, initial, navigate, onAccessRevoked, onArticleDeleted, onArticleBanned } = $props();

  const ALLOWED_IMAGE_TYPES = ["image/png", "image/jpeg", "image/gif", "image/webp"];
  const MAX_IMAGE_BYTES = 8 * 1024 * 1024;
  const NATIVE_SHELL = typeof navigator !== "undefined" && /CoskribShell\//.test(navigator.userAgent);
  const SNAPSHOT_DELAY_MS = 1800;
  const SNAPSHOT_MIN_INTERVAL_MS = 3000;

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
  let commentsOpen = $state(false);
  let commentsCount = $state(0);
  let commentPulse = $state(0);
  let commentsRealtimeSeen = false;
  let commentsRefreshTick = $state(0);
  let historyOpen = $state(false);
  let membersOpen = $state(false);
  let pendingRequestsCount = $state(0);
  let editRequesting = $state(false);
  let editRequested = $state(false);
  let contextMenu = $state({ open: false, x: 0, y: 0, onImage: false, image: null, editable: false, linkHref: "" });
  let editorHost = $state(null);
  let fileInput = $state(null);
  let mdInput = $state(null);
  let focusMode = $state(false);
  let outlineOpen = $state(false);
  let headerStuck = $state(false);
  let mobileKeyboardOpen = $state(false);
  let mobileDockBottom = $state(0);
  let searchOpen = $state(false);
  let searchQuery = $state("");
  let searchCount = $state(0);
  let searchIndex = $state(-1);
  let searchInput = $state(null);
  let slashMenu = $state({ open: false, x: 0, y: 0 });
  let floatingToolbar = $state({ visible: false, x: 0, y: 0, below: false });

  let editor = null;
  let provider = null;
  let ydoc = null;
  let awareness = null;
  let alive = true;
  let navigatingAway = false;
  let snapshotTimer = null;
  let snapshotDirty = false;
  let lastSnapshotSentAt = 0;
  let typingTimer = null;
  let idleTimer = null;
  let sseRefreshTimer = null;
  let refreshInFlight = null;
  let refreshQueued = false;
  let outlineSpyFrame = 0;
  let positionTimer = null;
  let restoredPosition = false;
  let hashScrolled = false;
  let pendingPollTimer = null;
  let cursorObserver = null;
  let cursorFrame = 0;
  const cursorPositions = new Map();

  const editable = $derived(article.canEdit && transport.mode === "ws" && transport.synced);
  const isReadOnly = $derived(!article.canEdit);
  const showFallbackNotice = $derived(article.canEdit && transport.mode === "sse");
  const uploading = $derived(uploadCount > 0);

  const saveLabel = $derived.by(() => {
    if (uploadCount > 0) return uploadName ? t("正在上传 {name}…", { name: truncateText(uploadName, 26) }) : t("正在上传图片…");
    if (!article.canEdit) return t("只读模式 · 内容实时同步");
    if (transport.mode === "sse") return t("只读同步中 · 正在重连实时编辑");
    if (!(transport.mode === "ws" && transport.synced)) return t("正在连接实时编辑…");
    if (saveState === "saving") return t("正在保存…");
    return t("已自动保存 · 实时同步");
  });

  $effect(() => {
    const value = editable;
    editor?.setEditable(value);
    if (!value) closeContextMenu();
    scheduleMobileKeyboardUpdate();
  });

  $effect(() => {
    const label = t("共享文档正文");
    editorHost?.querySelector(".ProseMirror")?.setAttribute("aria-label", label);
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
    if (!snapshotDirty) return true;
    if (!editor || !provider) return false;
    if (!provider.canSendEdits() || editor.composing) return false;
    const snapshot = editor.serialize();
    const seq = provider.sendSnapshot(snapshot.markdown, snapshot.text);
    if (!seq) return false;
    snapshotDirty = false;
    lastSnapshotSentAt = Date.now();
    return true;
  }

  function snapshotPayload() {
    if (!editor || !provider) return null;
    const snapshot = editor.serialize();
    return provider.snapshotPayload(snapshot.markdown, snapshot.text);
  }

  function flushSnapshotKeepalive() {
    if (!snapshotDirty || !editable || !provider || !editor || editor.composing) return;
    const payload = snapshotPayload();
    if (!payload) return;
    if (snapshotTimer) {
      clearTimeout(snapshotTimer);
      snapshotTimer = null;
    }
    snapshotDirty = false;
    lastSnapshotSentAt = Date.now();
    api.saveSnapshot(slug, payload, { keepalive: true }).catch(() => {
      snapshotDirty = true;
    });
  }

  function scheduleSnapshot(delay = SNAPSHOT_DELAY_MS) {
    if (snapshotTimer || !snapshotDirty) return;
    const wait = Math.max(delay, SNAPSHOT_MIN_INTERVAL_MS - (Date.now() - lastSnapshotSentAt), 0);
    snapshotTimer = setTimeout(() => {
      snapshotTimer = null;
      const sent = flushSnapshot();
      if (!sent && snapshotDirty && editable && !editor?.composing) {
        scheduleSnapshot(1000);
      }
    }, wait);
  }

  function markSnapshotDirty(delay = SNAPSHOT_DELAY_MS) {
    snapshotDirty = true;
    scheduleSnapshot(delay);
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
    saveState = "saving";
    markTyping();
    markSnapshotDirty();
  }

  function handleUpdateAck() {
    if (!alive || !provider) return;
    if (!provider.hasPendingLocalUpdates() && transport.mode === "ws" && transport.synced) {
      saveState = "saved";
    }
  }

  function handleSnapshotStale() {
    if (!alive || !article.canEdit) return;
    markSnapshotDirty(300);
  }

  function handleSnapshotRequested() {
    if (!alive || !article.canEdit) return;
    markSnapshotDirty(200);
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
        anonName: state.user.anonName || "",
        anonNumber: state.user.anonNumber ?? null,
        color: state.user.color || "#B84A2B",
        avatarUrl: state.user.avatarUrl || "",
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

  function applyCommentsCount(count) {
    const next = Number.isFinite(Number(count)) ? Number(count) : 0;
    commentsCount = next;
  }

  function handleCommentsUpdated(event) {
    if (!alive) return;
    commentsRealtimeSeen = true;
    const next = Number(event?.count) || 0;
    const prev = commentsCount;
    commentsCount = next;
    if (commentsOpen) commentsRefreshTick += 1;
    const isOwn = event?.by != null && Number(event.by) === Number(me?.anonNumber);
    if (event?.added && next > prev && !isOwn) {
      commentPulse += 1;
    }
  }

  async function loadInitialComments() {
    try {
      const result = await api.comments(slug);
      if (!alive) return;
      if (!commentsRealtimeSeen) commentsCount = (result.comments || []).length;
    } catch {
      // Comments count is best-effort; opening the panel will retry.
    }
  }

  async function loadPendingRequests() {
    if (!article.isOwner) {
      pendingRequestsCount = 0;
      return;
    }
    try {
      const result = await api.requests(slug);
      if (!alive) return;
      pendingRequestsCount = (result.requests || []).filter((r) => r.status === "pending").length;
    } catch {
      // Only used for the owner badge; keep the previous count on failure.
    }
  }

  function openMembers() {
    membersOpen = true;
    closeContextMenu();
  }

  function syncRemoteCursorPositions(animate = true) {
    if (!editorHost) return;
    const reduce = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    const seen = new Set();
    editorHost.querySelectorAll(".remote-cursor[data-client-id]").forEach((node) => {
      const id = node.dataset.clientId;
      if (!id) return;
      seen.add(id);
      const rect = node.getBoundingClientRect();
      const prev = cursorPositions.get(id);
      cursorPositions.set(id, { left: rect.left, top: rect.top });
      if (!animate || reduce || !prev) return;
      const dx = prev.left - rect.left;
      const dy = prev.top - rect.top;
      if (Math.abs(dx) < 1 && Math.abs(dy) < 1) return;
      const label = node.querySelector(".remote-cursor-label");
      if (!label || typeof label.animate !== "function") return;
      let tx = 0;
      let ty = 0;
      try {
        const transform = getComputedStyle(label).transform;
        if (transform && transform !== "none") {
          const matrix = new DOMMatrixReadOnly(transform);
          tx = matrix.m41;
          ty = matrix.m42;
        }
      } catch {
        tx = 0;
        ty = 0;
      }
      label.getAnimations?.().forEach((animation) => animation.cancel());
      label.animate(
        [
          { transform: `translate(${dx + tx}px, ${dy + ty}px)` },
          { transform: "translate(0px, 0px)" },
        ],
        { duration: 300, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)" },
      );
    });
    for (const id of Array.from(cursorPositions.keys())) {
      if (!seen.has(id)) cursorPositions.delete(id);
    }
  }

  function scheduleCursorSync() {
    if (cursorFrame) return;
    cursorFrame = requestAnimationFrame(() => {
      cursorFrame = 0;
      syncRemoteCursorPositions(true);
    });
  }

  async function handleRevoked() {
    if (navigatingAway) return;
    try {
      const next = await api.fetchArticle(slug);
      if (!alive) return;
      article = next.article;
      provider?.setCanEdit(next.article.canEdit);
      provider?.reauthorize();
      toast.info(t("访问权限已更新"));
    } catch (err) {
      if (!alive) return;
      if (err instanceof ApiError && (err.code === "password_required" || err.code === "identity_required")) {
        navigatingAway = true;
        provider?.close();
        article = { ...article, canEdit: false };
        onAccessRevoked?.();
      } else if (err instanceof ApiError && err.code === "banned") {
        handleBanned();
      } else if (err instanceof ApiError && err.code === "not_found") {
        handleDeleted(t("这篇文章已不存在"));
      } else {
        toast.error(err?.message || t("刷新文档状态失败"));
        provider?.reauthorize();
      }
    }
  }

  async function handleAccessGranted() {
    await refreshArticle({ silent: true });
    if (alive && article.canEdit) {
      toast.success(t("编辑申请已通过，现在可以编辑"));
    }
  }

  function handleDeleted(message) {
    if (navigatingAway) return;
    navigatingAway = true;
    settingsOpen = false;
    deleteOpen = false;
    toast.info(message);
    onArticleDeleted?.();
  }

  function handleBanned() {
    if (navigatingAway) return;
    navigatingAway = true;
    provider?.close();
    settingsOpen = false;
    commentsOpen = false;
    historyOpen = false;
    onArticleBanned?.(t("你已被 Owner 移出这篇文章，无法继续访问。"));
  }

  async function handleRequestEdit() {
    if (editRequesting || editRequested) return;
    editRequesting = true;
    try {
      await api.requestEdit(slug, "");
      editRequested = true;
      toast.success(t("已向 Owner 提交编辑申请，批准后即可编辑"));
    } catch (err) {
      if (err instanceof ApiError && err.code === "already_editor") {
        await refreshArticle({ silent: true });
      } else if (err instanceof ApiError && err.code === "banned") {
        handleBanned();
      } else {
        toast.error(err?.message || t("提交编辑申请失败"));
      }
    } finally {
      editRequesting = false;
    }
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
        } else if (err instanceof ApiError && err.code === "banned") {
          handleBanned();
        } else if (err instanceof ApiError && err.code === "not_found") {
          handleDeleted(t("这篇文章已不存在"));
        } else if (!silent) {
          toast.error(err?.message || t("刷新文档状态失败"));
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
      if (snapshotDirty) scheduleSnapshot(200);
      if (!restoredPosition) restoreLastPosition();
      if (reconnected) refreshArticle({ silent: true });
    }
  }

  function handleProviderError(event) {
    if (!alive) return;
    const code = event?.code || "";
    if (code === "password_required" || code === "identity_required" || code === "read_only") {
      refreshArticle({ silent: true });
      return;
    }
    if (code === "stale_doc") {
      window.location.reload();
      return;
    }
    if (code === "snapshot_too_large") {
      toast.error(t("文档内容超出保存上限（25 万字符），导出与 SEO 快照暂未更新"));
    } else if (code === "snapshot_failed") {
      snapshotDirty = true;
      scheduleSnapshot(1000);
      toast.error(t("文档快照保存失败，请检查网络后重试"));
    } else if (code === "sync_failed") {
      toast.error(event.message || t("无法应用服务器文档状态"));
    } else if (code === "update_too_large") {
      toast.error(t("文档更新过大，未能同步到服务器"));
    } else if (code === "invalid_update") {
      toast.error(t("文档更新无效，请刷新页面后重试"));
    } else if (code === "rate_limited") {
      toast.error(t("操作过于频繁，请稍后再试"));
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
        next ? t("已锁定：新访客只读，现有成员继续编辑") : t("已解锁：新访客现在可以加入编辑"),
      );
    } catch (err) {
      if (err instanceof ApiError && err.code === "owner_only") {
        toast.error(t("只有 Owner 可以锁定文档"));
      } else {
        toast.error(err?.message || t("操作失败，请稍后重试"));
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
      toast.success(t("你已成为 /{slug} 的 Owner", { slug }));
    } catch (err) {
      if (err instanceof ApiError && err.code === "already_owned") {
        await refreshArticle({ silent: true });
        toast.info(t("这篇文档已经被其他人认领了"));
      } else {
        toast.error(err?.message || t("认领失败，请稍后重试"));
      }
    } finally {
      claimPending = false;
    }
  }

  async function handleDownload(format) {
    if (editable && provider && editor && !editor.composing) {
      const payload = snapshotPayload();
      if (payload) {
        try {
          const result = await api.saveSnapshot(slug, payload);
          if (result?.stored) {
            snapshotDirty = false;
            lastSnapshotSentAt = Date.now();
            if (snapshotTimer) {
              clearTimeout(snapshotTimer);
              snapshotTimer = null;
            }
          }
        } catch (err) {
          if (err instanceof ApiError && err.code === "stale_doc") {
            window.location.reload();
            return;
          }
          // Export still uses the last persisted snapshot if this fails.
        }
      }
    }
    const link = document.createElement("a");
    link.href = api.exportUrl(slug, format, currentLanguage());
    link.rel = "noopener";
    if (format === "pdf") link.target = "_blank";
    document.body.appendChild(link);
    link.click();
    link.remove();
  }

  async function handleCopyLink() {
    const ok = await copyText(`${window.location.origin}/${slug}`);
    if (ok) toast.success(t("链接已复制"));
    else toast.error(t("复制失败，请手动复制地址栏链接"));
  }

  function handleSettingsChanged() {
    return refreshArticle({ silent: true });
  }

  function handleDialogDeleted() {
    deleteOpen = false;
    handleDeleted(t("文章已删除"));
  }

  // -------------------------------------------------------------------------
  // Images: toolbar button, right-click menu, paste, drop
  // -------------------------------------------------------------------------

  function openImagePicker() {
    if (!editable) {
      toast.info(t("当前是只读状态，暂时不能插入图片"));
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

  async function handleMarkdownFileInput(event) {
    const files = Array.from(event.currentTarget.files || []);
    event.currentTarget.value = "";
    const file = files[0];
    if (!file) return;
    if (!editable) {
      toast.info(t("当前是只读状态，暂时不能导入 Markdown"));
      return;
    }
    try {
      const text = await file.text();
      if (editor?.insertMarkdown(text)) toast.success(t("已导入 {name}", { name: file.name || "Markdown" }));
    } catch {
      toast.error(t("读取 Markdown 文件失败"));
    }
  }

  async function handleFiles(fileList) {
    const files = Array.from(fileList || []);
    const images = files.filter((file) => file.type.startsWith("image/"));
    if (images.length === 0) return;
    if (!editor || !editable) {
      toast.info(t("当前是只读状态，暂时不能插入图片"));
      return;
    }
    let uploadedAny = false;
    for (const file of images) {
      if (!ALLOWED_IMAGE_TYPES.includes(file.type)) {
        toast.error(t("{name}：仅支持 PNG、JPG、GIF、WebP", { name: file.name || t("图片") }));
        continue;
      }
      if (file.size > MAX_IMAGE_BYTES) {
        toast.error(t("{name}：超过 8 MB 上限", { name: file.name || t("图片") }));
        continue;
      }
      uploadCount += 1;
      uploadName = file.name || t("图片");
      try {
        const attachment = await api.uploadAttachment(slug, file);
        if (!alive || !editor) break;
        if (!editable) {
          toast.info(t("文档权限已变化，图片未插入"));
          continue;
        }
        editor.insertImage(attachment);
        uploadedAny = true;
      } catch (err) {
        if (err instanceof ApiError && isAuthOrGateError(err)) {
          toast.error(t("权限已变化，图片未上传"));
          refreshArticle({ silent: true });
        } else {
          toast.error(t("图片上传失败：{message}", { message: err?.message || t("请重试") }));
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
        filename: imageEl.dataset.filename || img?.alt || t("图片"),
        attachmentId: imageEl.dataset.attachmentId || "",
        width: img?.naturalWidth || 0,
        height: img?.naturalHeight || 0,
      };
    }
    const linkEl = event.target instanceof Element ? event.target.closest("a.md-link") : null;
    const linkHref = linkEl?.getAttribute("href") || "";
    const width = 264;
    const height = image ? 350 : linkHref ? 390 : 320;
    slashMenu = { open: false, x: 0, y: 0 };
    contextMenu = {
      open: true,
      x: Math.max(8, Math.min(event.clientX, window.innerWidth - width - 8)),
      y: Math.max(8, Math.min(event.clientY, window.innerHeight - height - 8)),
      onImage: !!image,
      image,
      editable: true,
      linkHref,
    };
  }

  function openContextLink() {
    const href = contextMenu.linkHref;
    closeContextMenu();
    if (href) window.open(href, "_blank", "noopener,noreferrer");
  }

  function editContextLink() {
    closeContextMenu();
    editor?.requestLink();
  }

  function removeContextLink() {
    closeContextMenu();
    editor?.removeLink();
  }

  async function copyPayload(kind) {
    closeContextMenu();
    const payload = editor?.copyPayload();
    if (!payload) return;
    try {
      if (kind === "markdown") {
        await copyText(payload.markdown);
        toast.success(t("已复制为 Markdown"));
      } else if (navigator.clipboard?.write && typeof ClipboardItem !== "undefined") {
        await navigator.clipboard.write([
          new ClipboardItem({
            "text/html": new Blob([payload.html], { type: "text/html" }),
            "text/plain": new Blob([payload.text], { type: "text/plain" }),
          }),
        ]);
        toast.success(t("已复制为富文本"));
      } else {
        await copyText(payload.text);
        toast.success(t("已复制为纯文本"));
      }
    } catch {
      toast.error(t("复制失败，请重试"));
    }
  }

  function openSearch() {
    searchOpen = true;
    slashMenu = { open: false, x: 0, y: 0 };
    setTimeout(() => {
      searchInput?.focus();
      searchInput?.select();
    }, 0);
  }

  function closeSearch() {
    searchOpen = false;
    searchQuery = "";
    searchCount = 0;
    searchIndex = -1;
    editor?.clearSearch();
    editor?.focus();
  }

  function runSearch(query) {
    searchQuery = query;
    if (!editor) return;
    const result = editor.search(query);
    searchCount = result.count;
    searchIndex = result.index;
  }

  function stepSearch(direction) {
    const result = editor?.searchStep(direction) || { count: 0, index: -1 };
    searchCount = result.count;
    searchIndex = result.index;
  }

  function toggleFocusMode(value = !focusMode) {
    focusMode = value;
    closeContextMenu();
    if (focusMode) {
      slashMenu = { open: false, x: 0, y: 0 };
      outlineOpen = false;
    }
  }

  function handleSlashRequest(position) {
    if (!editable) return;
    slashMenu = {
      open: true,
      x: Math.max(8, Math.min(position.x, window.innerWidth - 240)),
      y: Math.max(8, Math.min(position.y + 6, window.innerHeight - 300)),
    };
  }

  function chooseSlash(command) {
    slashMenu = { open: false, x: 0, y: 0 };
    if (!editable || !editor) return;
    if (command === "image") {
      editor.deleteSlashBeforeCursor();
      openImagePicker();
      return;
    }
    if (command === "link") {
      editor.deleteSlashBeforeCursor();
      editor.requestLink();
      return;
    }
    editor.deleteSlashBeforeCursor();
    if (command === "divider") editor.insertHorizontalRule();
    else editor.toggleBlock(command);
  }

  function handleSelectionChange(info) {
    floatingToolbar = {
      visible: !!info?.visible && !contextMenu.open && !slashMenu.open,
      x: info?.x || 0,
      y: info?.y || 0,
      below: !!info?.below,
    };
    scheduleSavePosition();
    if (focusMode && info?.visible) {
      const target = window.innerHeight * 0.45;
      if (Math.abs(info.y - target) > 140 && !editor?.hasSelection()) {
        window.scrollBy({ top: info.y - target, behavior: "auto" });
      }
    }
  }

  function positionStorageKey() {
    return `coskrib:pos:${slug}`;
  }

  function scheduleSavePosition() {
    if (!editor || !restoredPosition) return;
    if (positionTimer) clearTimeout(positionTimer);
    positionTimer = setTimeout(() => {
      positionTimer = null;
      if (!editor || !alive) return;
      try {
        localStorage.setItem(
          positionStorageKey(),
          JSON.stringify({ pos: editor.getCursorPos(), scrollY: window.scrollY }),
        );
      } catch {
        // Storage may be disabled; position restore is a convenience only.
      }
    }, 250);
  }

  $effect(() => {
    const headings = toolbar.headings || [];
    if (hashScrolled || !editor || headings.length === 0) return;
    let hash = "";
    try {
      hash = decodeURIComponent(window.location.hash.replace(/^#/, ""));
    } catch {
      return;
    }
    if (!hash) return;
    const counts = new Map();
    for (let index = 0; index < headings.length; index += 1) {
      const base = slugifyHeading(headings[index].text);
      const count = (counts.get(base) || 0) + 1;
      counts.set(base, count);
      const id = count === 1 ? base : `${base}-${count}`;
      if (id === hash) {
        hashScrolled = true;
        requestAnimationFrame(() => editor?.scrollToHeading(index));
        break;
      }
    }
  });

  function restoreLastPosition() {
    if (restoredPosition || !editor || window.location.hash) {
      restoredPosition = true;
      return;
    }
    restoredPosition = true;
    try {
      const raw = localStorage.getItem(positionStorageKey());
      if (!raw) return;
      const saved = JSON.parse(raw);
      if (Number.isFinite(saved?.pos)) editor.restoreCursorPos(saved.pos);
      if (Number.isFinite(saved?.scrollY)) {
        requestAnimationFrame(() => window.scrollTo({ top: saved.scrollY, behavior: "auto" }));
      }
    } catch {
      // Ignore corrupt stored positions.
    }
  }

  function applyContextMark(name) {
    closeContextMenu();
    editor?.toggleMark(name);
  }



  function handleWindowClick(event) {
    const target = event?.target instanceof Element ? event.target : null;
    closeContextMenu();
    if (slashMenu.open) slashMenu = { open: false, x: 0, y: 0 };
    if (outlineOpen && !target?.closest(".outline-drawer, .outline-chip, .outline-mobile-btn")) {
      outlineOpen = false;
    }
  }

  function handleWindowKeydown(event) {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") {
      event.preventDefault();
      openSearch();
      return;
    }
    if (event.key === "Escape") {
      closeContextMenu();
      if (slashMenu.open) slashMenu = { open: false, x: 0, y: 0 };
      else if (outlineOpen) outlineOpen = false;
      else if (searchOpen) closeSearch();
      else if (focusMode) toggleFocusMode(false);
    }
  }

  function handleWindowScroll(event) {
    const target = event?.target;
    // Wheel/touch scrolling inside the slash menu, context menu or outline
    // drawer must not dismiss that popup. Only page scrolling closes them.
    if (target instanceof Element && target.closest(".slash-menu, .ctx-menu, .outline-drawer")) {
      return;
    }
    const y = window.scrollY;
    const nextStuck = headerStuck ? y > 20 : y > 96;
    if (nextStuck !== headerStuck) headerStuck = nextStuck;
    closeContextMenu();
    if (slashMenu.open) slashMenu = { open: false, x: 0, y: 0 };
    scheduleOutlineSpy();
    scheduleSavePosition();
  }

  let keyboardBaselineHeight = 0;
  let keyboardBaselineWidth = 0;

  function updateMobileKeyboard() {
    if (typeof window === "undefined") return;
    const mobile = window.matchMedia("(max-width: 720px)").matches;
    const active = document.activeElement;
    const editing =
      mobile &&
      editable &&
      !!active &&
      (!!editorHost?.contains(active) || !!active.closest?.(".mobile-format-dock"));
    if (NATIVE_SHELL) {
      // The native shell resizes the WebView once the IME animation settles
      // (and before it starts hiding), so only the layout viewport is trusted.
      // visualViewport still changes mid-animation and would toggle the dock.
      if (!keyboardBaselineHeight || window.innerWidth !== keyboardBaselineWidth) {
        keyboardBaselineWidth = window.innerWidth;
        keyboardBaselineHeight = window.innerHeight;
      }
      const shrunk = keyboardBaselineHeight - window.innerHeight > 20;
      if (!shrunk) keyboardBaselineHeight = Math.max(keyboardBaselineHeight, window.innerHeight);
      mobileKeyboardOpen = editing && shrunk;
      mobileDockBottom = 0;
      return;
    }
    const vv = window.visualViewport;
    const visualHeight = vv?.height || window.innerHeight;
    if (!keyboardBaselineHeight || window.innerWidth !== keyboardBaselineWidth) {
      keyboardBaselineWidth = window.innerWidth;
      keyboardBaselineHeight = Math.max(window.innerHeight, visualHeight);
    }
    const layoutShrunk = keyboardBaselineHeight - window.innerHeight > 90;
    const visualShrunk = keyboardBaselineHeight - visualHeight > 90;
    const keyboard = layoutShrunk || visualShrunk;
    if (!keyboard) {
      keyboardBaselineHeight = Math.max(keyboardBaselineHeight, window.innerHeight, visualHeight);
    }
    mobileKeyboardOpen = editing && keyboard;
    if (keyboard && visualShrunk && !layoutShrunk) {
      mobileDockBottom = Math.max(0, window.innerHeight - (visualHeight + (vv?.offsetTop || 0)));
    } else {
      mobileDockBottom = 0;
    }
  }

  let keyboardFrame = 0;
  function scheduleMobileKeyboardUpdate() {
    if (keyboardFrame) return;
    keyboardFrame = requestAnimationFrame(() => {
      keyboardFrame = 0;
      updateMobileKeyboard();
    });
  }

  function handleWindowFocus() {
    if (document.visibilityState === "visible" && article.isOwner) loadPendingRequests();
  }

  function handleWindowResize() {
    closeContextMenu();
    scheduleMobileKeyboardUpdate();
  }

  function handleOnline() {
    provider?.forceReconnect();
  }

  function handlePageHide() {
    flushSnapshotKeepalive();
  }

  function handleVisibilityChange() {
    if (document.visibilityState === "hidden") flushSnapshotKeepalive();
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
    if (files.length > 0) {
      event.preventDefault();
      event.stopPropagation();
      closeContextMenu();
      handleFiles(files);
      return;
    }
    if (!editable) return;
    const plain = event.clipboardData?.getData("text/plain") || "";
    if (plain && looksLikeMarkdown(plain)) {
      event.preventDefault();
      event.stopPropagation();
      closeContextMenu();
      if (editor?.insertMarkdown(plain)) toast.success(t("已按 Markdown 导入"));
    }
  }

  function handleDragOverCapture(event) {
    if (!editable) return;
    const types = event.dataTransfer?.types;
    if (!types) return;
    const hasFiles = Array.from(types).includes("Files");
    if (hasFiles) event.preventDefault();
  }

  function handleDropCapture(event) {
    const allFiles = Array.from(event.dataTransfer?.files || []);
    if (allFiles.length === 0 || !editable) return;
    const imageFiles = allFiles.filter((file) => file.type.startsWith("image/"));
    const markdownFiles = allFiles.filter(
      (file) => /\.(md|markdown)$/i.test(file.name) || file.type === "text/markdown",
    );
    if (imageFiles.length === 0 && markdownFiles.length === 0) return;
    event.preventDefault();
    event.stopPropagation();
    closeContextMenu();
    if (imageFiles.length > 0) handleFiles(imageFiles);
    markdownFiles.forEach(async (file) => {
      try {
        const text = await file.text();
        if (editor?.insertMarkdown(text)) toast.success(t("已导入 {name}", { name: file.name || "Markdown" }));
      } catch {
        toast.error(t("读取 Markdown 文件失败"));
      }
    });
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
      toast.error(t("链接无效，请检查后重试"));
    }
  }

  function handleLinkRemove() {
    editor?.removeLink();
    linkDialog = { ...linkDialog, open: false };
  }

  $effect(() => {
    if (!settingsOpen) return;
    const id = acquireBackGuard(() => {
      settingsOpen = false;
    });
    return () => releaseBackGuard(id);
  });

  $effect(() => {
    if (!deleteOpen) return;
    const id = acquireBackGuard(() => {
      deleteOpen = false;
    });
    return () => releaseBackGuard(id);
  });

  $effect(() => {
    if (!commentsOpen) return;
    const id = acquireBackGuard(() => {
      commentsOpen = false;
    });
    return () => releaseBackGuard(id);
  });

  $effect(() => {
    if (!historyOpen) return;
    const id = acquireBackGuard(() => {
      historyOpen = false;
    });
    return () => releaseBackGuard(id);
  });

  $effect(() => {
    if (!membersOpen) return;
    const id = acquireBackGuard(() => {
      membersOpen = false;
    });
    return () => releaseBackGuard(id);
  });

  $effect(() => {
    if (!linkDialog.open) return;
    const id = acquireBackGuard(() => {
      closeLinkDialog();
    });
    return () => releaseBackGuard(id);
  });

  $effect(() => {
    if (!outlineOpen) return;
    const id = acquireBackGuard(() => {
      outlineOpen = false;
    });
    return () => releaseBackGuard(id);
  });

  $effect(() => {
    if (!searchOpen) return;
    const id = acquireBackGuard(() => {
      closeSearch();
    });
    return () => releaseBackGuard(id);
  });

  $effect(() => {
    if (!focusMode) return;
    const id = acquireBackGuard(() => {
      toggleFocusMode(false);
    });
    return () => releaseBackGuard(id);
  });

  $effect(() => {
    if (!lightbox) return;
    const id = acquireBackGuard(() => {
      lightbox = null;
    });
    return () => releaseBackGuard(id);
  });

  $effect(() => {
    if (!contextMenu.open) return;
    const id = acquireBackGuard(() => {
      closeContextMenu();
    });
    return () => releaseBackGuard(id);
  });

  $effect(() => {
    if (!slashMenu.open) return;
    const id = acquireBackGuard(() => {
      slashMenu = { open: false, x: 0, y: 0 };
    });
    return () => releaseBackGuard(id);
  });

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
      onSelectionChange: handleSelectionChange,
      onSlashRequest: handleSlashRequest,
      onCompositionStart: () => provider?.beginComposition(),
      onCompositionEnd: () => {
        provider?.endComposition();
        if (snapshotDirty) scheduleSnapshot(200);
      },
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
      user: {
        name: me.nickname || me.anonName,
        anonName: me.anonName,
        anonNumber: me.anonNumber,
        color: anonColor(me.anonNumber),
        avatarUrl: me.avatarUrl || "",
      },
      handlers: {
        onMode: handleProviderMode,
        onPresence: (count) => {
          if (alive) online = count;
        },
        onArticleUpdated: () => {
          refreshArticle({ silent: true });
          loadPendingRequests();
        },
        onCommentsUpdated: handleCommentsUpdated,
        onUpdateAck: handleUpdateAck,
        onSnapshotStale: handleSnapshotStale,
        onSnapshotRequested: handleSnapshotRequested,
        onAccessGranted: handleAccessGranted,
        onAccessRevoked: handleRevoked,
        onArticleDeleted: () => handleDeleted(t("这篇文章已被 Owner 删除")),
        onIdentityBanned: handleBanned,
        onDocReplaced: () => {
          if (alive) window.location.reload();
        },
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
    window.addEventListener("pagehide", handlePageHide);
    document.addEventListener("visibilitychange", handleVisibilityChange);
    editorHost.addEventListener("focusin", scheduleMobileKeyboardUpdate);
    editorHost.addEventListener("focusout", scheduleMobileKeyboardUpdate);
    document.addEventListener("selectionchange", scheduleMobileKeyboardUpdate);
    if (!NATIVE_SHELL) {
      window.visualViewport?.addEventListener("resize", scheduleMobileKeyboardUpdate);
      window.visualViewport?.addEventListener("scroll", scheduleMobileKeyboardUpdate);
    }
    window.addEventListener("focus", handleWindowFocus);
    headerStuck = window.scrollY > 96;
    updateMobileKeyboard();
    loadInitialComments();
    loadPendingRequests();
    pendingPollTimer = setInterval(() => {
      if (document.visibilityState === "visible" && article.isOwner) loadPendingRequests();
    }, 20000);
    cursorObserver = new MutationObserver(scheduleCursorSync);
    cursorObserver.observe(editorHost, { childList: true, subtree: true });
    syncRemoteCursorPositions(false);
  });

  onDestroy(() => {
    const hadPendingSnapshot = snapshotTimer !== null || snapshotDirty;
    alive = false;
    if (snapshotTimer) {
      clearTimeout(snapshotTimer);
      snapshotTimer = null;
    }
    if (typingTimer) clearTimeout(typingTimer);
    if (idleTimer) clearTimeout(idleTimer);
    if (sseRefreshTimer) clearTimeout(sseRefreshTimer);
    if (outlineSpyFrame) cancelAnimationFrame(outlineSpyFrame);
    if (positionTimer) clearTimeout(positionTimer);
    if (pendingPollTimer) clearInterval(pendingPollTimer);
    if (cursorFrame) cancelAnimationFrame(cursorFrame);
    cursorObserver?.disconnect();
    cursorObserver = null;
    cursorPositions.clear();
    if (restoredPosition && editor) {
      try {
        localStorage.setItem(
          positionStorageKey(),
          JSON.stringify({ pos: editor.getCursorPos(), scrollY: window.scrollY }),
        );
      } catch {
        // Ignore storage failures on teardown.
      }
    }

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
    window.removeEventListener("pagehide", handlePageHide);
    document.removeEventListener("visibilitychange", handleVisibilityChange);
    window.removeEventListener("focus", handleWindowFocus);
    editorHost?.removeEventListener("focusin", scheduleMobileKeyboardUpdate);
    editorHost?.removeEventListener("focusout", scheduleMobileKeyboardUpdate);
    document.removeEventListener("selectionchange", scheduleMobileKeyboardUpdate);
    if (keyboardFrame) cancelAnimationFrame(keyboardFrame);
    if (!NATIVE_SHELL) {
      window.visualViewport?.removeEventListener("resize", scheduleMobileKeyboardUpdate);
      window.visualViewport?.removeEventListener("scroll", scheduleMobileKeyboardUpdate);
    }

    if (hadPendingSnapshot && snapshotDirty && editable && provider && editor && !editor.composing) {
      const payload = snapshotPayload();
      if (payload) {
        snapshotDirty = false;
        lastSnapshotSentAt = Date.now();
        api.saveSnapshot(slug, payload, { keepalive: true }).catch(() => {});
      }
    }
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

<div class={["page-shell", "workspace-shell", { "focus-mode": focusMode, "keyboard-open": mobileKeyboardOpen, "native-shell": NATIVE_SHELL }]}>
  <div class="ambient" aria-hidden="true"></div>

  {#if focusMode}
    <button class="focus-exit" type="button" aria-label={t("退出专注模式")} onclick={() => toggleFocusMode(false)}>
      <X size={15} strokeWidth={2.2} /> {t("退出专注")}
    </button>
  {/if}

  <main class="workspace-main">
    <div class={["workspace-grid", { "has-outline": (toolbar.headings?.length || 0) > 0 && !focusMode }]}>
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
        onFind={openSearch}
        onFocusMode={() => toggleFocusMode(true)}
        onOpenComments={() => { commentsOpen = true; closeContextMenu(); }}
        onOpenHistory={() => { historyOpen = true; closeContextMenu(); }}
        onOutline={() => { outlineOpen = true; closeContextMenu(); }}
        showOutline={(toolbar.headings?.length || 0) > 0 && !focusMode}
        headerStuck={headerStuck}
        commentsCount={commentsOpen ? commentsCount : 0}
        mobileCommentsCount={commentsCount}
        commentPulse={commentPulse}
        onOpenMembers={openMembers}
        pendingRequestsCount={pendingRequestsCount}
      />
      <div class="workspace-primary">

        {#if searchOpen}
          <div class="search-bar" role="search" aria-label={t("在文档中查找")}>
            <Search size={15} strokeWidth={2.1} />
            <input
              bind:this={searchInput}
              class="search-input"
              type="text"
              value={searchQuery}
              placeholder={t("在文档中查找…")}
              oninput={(event) => runSearch(event.currentTarget.value)}
              onkeydown={(event) => {
                if (event.key === "Enter") {
                  event.preventDefault();
                  if (event.shiftKey) stepSearch(-1);
                  else stepSearch(1);
                }
              }}
            />
            <span class="search-count">
              {searchQuery ? (searchCount > 0 ? `${searchIndex + 1} / ${searchCount}` : t("无匹配")) : ""}
            </span>
            <button class="icon-btn search-nav" type="button" aria-label={t("上一个匹配")} title={t("上一个 (Shift+Enter)")} onclick={() => stepSearch(-1)}>
              <ChevronUp size={15} strokeWidth={2.2} />
            </button>
            <button class="icon-btn search-nav" type="button" aria-label={t("下一个匹配")} title={t("下一个 (Enter)")} onclick={() => stepSearch(1)}>
              <ChevronDown size={15} strokeWidth={2.2} />
            </button>
            <button class="icon-btn search-nav" type="button" aria-label={t("关闭查找")} title={t("关闭 (Esc)")} onclick={closeSearch}>
              <X size={15} strokeWidth={2.2} />
            </button>
          </div>
        {/if}

      <section class="sheet editor-sheet" aria-label={t("共享文档 /{slug}", { slug })}>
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
        onLink={() => editor?.requestLink()}
        onImage={openImagePicker}
      />

      {#if isReadOnly}
        {#if article.role === "comment"}
          <div class="mode-banner comment" role="status">
            <span class="mode-icon"><LockKeyhole size={16} strokeWidth={2} /></span>
            <div class="mode-copy">
              <strong>{t("评论模式 · 你可以查看和评论，但不能编辑正文")}</strong>
              <span>{t("你不是这篇文章的协作者；可以在右侧评论面板留言，Owner 授予编辑权限后即可参与编辑。")}</span>
            </div>
          </div>
        {:else}
          <div class="mode-banner readonly" role="status">
            <span class="mode-icon"><LockKeyhole size={16} strokeWidth={2} /></span>
            <div class="mode-copy">
              <strong>{article.locked ? t("已锁定 · 你目前是只读访客") : t("只读模式 · 你目前是只读访客")}</strong>
              <span>
                {#if article.role === "viewer" && article.locked}
                  {t("已有成员和 Owner 仍可继续实时编辑；你可以申请编辑权限，Owner 批准后即可参与。")}
                {:else}
                  {t("你可以查看和下载当前内容，但不能编辑正文。")}
                {/if}
              </span>
            </div>
            {#if !article.isOwner && article.role === "viewer"}
              <button
                class="btn btn-ink btn-sm mode-action"
                type="button"
                onclick={handleRequestEdit}
                disabled={editRequesting || editRequested}
              >
                <UserPlus size={14} strokeWidth={2} />
                {editRequested ? t("已提交申请") : editRequesting ? t("提交中…") : t("申请编辑")}
              </button>
            {/if}
          </div>
        {/if}
      {:else if showFallbackNotice}
        <div class="mode-banner fallback" role="status">
          <span class="mode-icon"><WifiOff size={16} strokeWidth={2} /></span>
          <div class="mode-copy">
            <strong>{t("实时编辑连接中断 · 正在只读同步")}</strong>
            <span>{t("已自动切换到 SSE 保持内容同步，并在后台重连 WebSocket；恢复后即可继续编辑。")}</span>
          </div>
        </div>
      {/if}

      <div class={["editor-body", { readonly: !editable }]}>
        <div class="editor-host" bind:this={editorHost}></div>
        {#if toolbar.docEmpty}
          <div class={["editor-placeholder", { readonly: !editable }]} aria-hidden="true">
            {#if editable}
              <p class="placeholder-title">{t("开始写点什么…")}</p>
              <p class="placeholder-hint">
                {t("支持")} <code>{t("**加粗**")}</code>{t("、")}<code>{t("*斜体*")}</code>{t("、")}<code>{t("||剧透||")}</code> {t("等 Markdown 快捷输入；右键或直接粘贴可插入图片。")}
              </p>
            {:else if article.canEdit}
              <p class="placeholder-title">{t("正在同步文档…")}</p>
              <p class="placeholder-hint">{t("连接建立后就可以直接开始编辑。")}</p>
            {:else}
              <p class="placeholder-title">{t("文档还是空的")}</p>
              <p class="placeholder-hint">{t("等待成员写下第一行。")}</p>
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
        <p class="editor-eyebrow">
          <span>COSKRIB</span>
          <span class="eyebrow-dot">·</span>
          <span>{article.visibility === "private" ? t("私密") : t("公开")}</span>
          {#if article.locked}
            <span class="eyebrow-dot">·</span>
            <span class="eyebrow-locked">{t("已锁定")}</span>
          {/if}
          <span class="eyebrow-dot">·</span>
          <a
            class="workspace-foot-link"
            href="/privacy"
            onclick={(event) => {
              event.preventDefault();
              navigate("/privacy");
            }}>{t("隐私说明")}</a
          >
          <span class="eyebrow-dot">·</span>
          <span class="app-version" title={t("Coskrib 版本")}>{APP_VERSION_LABEL}</span>
        </p>
        <div class="editor-meta">
          <span>{t("{count} 字符", { count: toolbar.charCount })}</span>
        </div>
      </footer>
      </section>
      </div>

      {#if (toolbar.headings?.length || 0) > 0 && !focusMode}
        <Outline headings={toolbar.headings} activeIndex={activeHeading} onSelect={handleOutlineSelect} {slug} />
      {/if}
    </div>
  </main>

  {#if outlineOpen}
    <div
      class="outline-drawer-backdrop"
      role="presentation"
      onclick={(event) => {
        if (event.target === event.currentTarget) outlineOpen = false;
      }}
    >
      <div class="outline-drawer" role="dialog" aria-label={t("文档大纲")}>
        <button class="outline-drawer-close icon-btn" type="button" aria-label={t("关闭大纲")} onclick={() => (outlineOpen = false)}>
          <X size={16} strokeWidth={2.2} />
        </button>
        <Outline
          headings={toolbar.headings || []}
          activeIndex={activeHeading}
          {slug}
          onSelect={(index) => {
            handleOutlineSelect(index);
            outlineOpen = false;
          }}
        />
      </div>
    </div>
  {/if}

  {#if floatingToolbar.visible && editable && !contextMenu.open && !slashMenu.open}
    <div
      class={["floating-toolbar", { below: floatingToolbar.below }]}
      role="toolbar"
      tabindex="-1"
      aria-label={t("选区格式")}
      style:left={`${floatingToolbar.x}px`}
      style:top={`${floatingToolbar.y}px`}
      onmousedown={(event) => event.preventDefault()}
    >
      <button
        class={["tool-btn", { active: toolbar.marks.strong }]}
        type="button"
        aria-label={t("选区加粗")}
        title={t("加粗")}
        onclick={() => editor?.toggleMark("strong")}
      >
        <Bold size={15} strokeWidth={2.4} />
      </button>
      <button
        class={["tool-btn", { active: toolbar.marks.em }]}
        type="button"
        aria-label={t("选区斜体")}
        title={t("斜体")}
        onclick={() => editor?.toggleMark("em")}
      >
        <Italic size={15} strokeWidth={2.1} />
      </button>
      <button
        class={["tool-btn", { active: toolbar.marks.underline }]}
        type="button"
        aria-label={t("选区下划线")}
        title={t("下划线")}
        onclick={() => editor?.toggleMark("underline")}
      >
        <Underline size={15} strokeWidth={2.1} />
      </button>
      <button
        class={["tool-btn", { active: toolbar.marks.strike }]}
        type="button"
        aria-label={t("选区删除线")}
        title={t("删除线")}
        onclick={() => editor?.toggleMark("strike")}
      >
        <Strikethrough size={15} strokeWidth={2.1} />
      </button>
      <button
        class={["tool-btn", { active: toolbar.marks.link || !!toolbar.linkHref }]}
        type="button"
        aria-label={t("选区链接")}
        title={t("链接")}
        onclick={() => editor?.requestLink()}
      >
        <Link2 size={15} strokeWidth={2} />
      </button>
    </div>
  {/if}

  {#if slashMenu.open && editable}
    <div
      class="slash-menu"
      role="menu"
      tabindex="-1"
      aria-label={t("插入命令")}
      style:left={`${slashMenu.x}px`}
      style:top={`${slashMenu.y}px`}
      onmousedown={(event) => event.preventDefault()}
      onwheel={(event) => event.stopPropagation()}
    >
      <button class="ctx-item" type="button" role="menuitem" onclick={() => chooseSlash("link")}>{t("链接")}</button>
      <button class="ctx-item" type="button" role="menuitem" onclick={() => chooseSlash("image")}>{t("上传图片")}</button>
    </div>
  {/if}

  {#if contextMenu.open}
    <div
      class="ctx-menu"
      role="menu"
      tabindex="-1"
      style:left={`${contextMenu.x}px`}
      style:top={`${contextMenu.y}px`}
      oncontextmenu={(event) => event.preventDefault()}
      onmousedown={(event) => event.preventDefault()}
      onwheel={(event) => event.stopPropagation()}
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
          <span>{t("查看大图")}</span>
        </button>
      {/if}
      {#if contextMenu.linkHref}
        <button class="ctx-item" type="button" role="menuitem" onclick={openContextLink}>
          <ExternalLink size={16} strokeWidth={2} />
          <span>{t("打开链接")}</span>
          <span class="ctx-kbd">{t("Ctrl/⌘ 点击")}</span>
        </button>
        <button class="ctx-item" type="button" role="menuitem" onclick={editContextLink}>
          <Pencil size={16} strokeWidth={2} />
          <span>{t("编辑链接")}</span>
        </button>
        <button class="ctx-item" type="button" role="menuitem" onclick={removeContextLink}>
          <Unlink size={16} strokeWidth={2} />
          <span>{t("移除链接")}</span>
        </button>
        <div class="ctx-sep" role="separator"></div>
      {/if}
      {#if contextMenu.editable}
        <div class="ctx-format" role="group" aria-label={t("文字格式")}>
          <button
            class={["ctx-format-btn", { active: toolbar.marks.strong }]}
            type="button"
            role="menuitemcheckbox"
            aria-checked={!!toolbar.marks.strong}
            aria-label={t("加粗")}
            title={t("加粗 (Ctrl/⌘+B)")}
            onclick={() => applyContextMark("strong")}
          >
            <Bold size={16} strokeWidth={2.4} />
          </button>
          <button
            class={["ctx-format-btn", { active: toolbar.marks.em }]}
            type="button"
            role="menuitemcheckbox"
            aria-checked={!!toolbar.marks.em}
            aria-label={t("斜体")}
            title={t("斜体 (Ctrl/⌘+I)")}
            onclick={() => applyContextMark("em")}
          >
            <Italic size={16} strokeWidth={2.1} />
          </button>
          <button
            class={["ctx-format-btn", { active: toolbar.marks.underline }]}
            type="button"
            role="menuitemcheckbox"
            aria-checked={!!toolbar.marks.underline}
            aria-label={t("下划线")}
            title={t("下划线 (Ctrl/⌘+U)")}
            onclick={() => applyContextMark("underline")}
          >
            <Underline size={16} strokeWidth={2.1} />
          </button>
          <button
            class={["ctx-format-btn", { active: toolbar.marks.strike }]}
            type="button"
            role="menuitemcheckbox"
            aria-checked={!!toolbar.marks.strike}
            aria-label={t("删除线")}
            title={t("删除线 (Ctrl/⌘+Shift+X)")}
            onclick={() => applyContextMark("strike")}
          >
            <Strikethrough size={16} strokeWidth={2.1} />
          </button>
        </div>
        <div class="ctx-sep" role="separator"></div>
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
        <span>{t("上传图片…")}</span>
      </button>
      <div class="ctx-sep" role="separator"></div>
      <button class="ctx-item" type="button" role="menuitem" onclick={() => copyPayload("markdown")}>
        <FileText size={16} strokeWidth={2} />
        <span>{t("复制为 Markdown")}</span>
      </button>
      <button class="ctx-item" type="button" role="menuitem" onclick={() => copyPayload("rich")}>
        <Copy size={16} strokeWidth={2} />
        <span>{t("复制为富文本")}</span>
      </button>
      {#if contextMenu.editable}
        <button
          class="ctx-item"
          type="button"
          role="menuitem"
          onclick={() => {
            closeContextMenu();
            mdInput?.click();
          }}
        >
          <FileText size={16} strokeWidth={2} />
          <span>{t("导入 Markdown…")}</span>
        </button>
      {/if}
      <p class="ctx-hint">{t("PNG / JPG / GIF / WebP · 最大 8 MB")}</p>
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
  <input
    bind:this={mdInput}
    class="sr-only"
    type="file"
    accept=".md,.markdown,text/markdown,text/plain"
    tabindex="-1"
    aria-hidden="true"
    onchange={handleMarkdownFileInput}
  />

  {#if editable && (NATIVE_SHELL || mobileKeyboardOpen)}
    <div
      class="mobile-format-dock"
      role="toolbar"
      aria-label={t("格式工具栏")}
      style:bottom={`${mobileDockBottom}px`}
      onmousedown={(event) => event.preventDefault()}
    >
      <button
        class="tool-btn"
        type="button"
        tabindex="-1"
        aria-label={t("撤销")}
        title={t("撤销")}
        disabled={!toolbar.canUndo}
        onclick={() => { editor?.undo(); editor?.focus(); }}
      >
        <Undo2 size={17} strokeWidth={2} />
      </button>
      <button
        class="tool-btn"
        type="button"
        tabindex="-1"
        aria-label={t("重做")}
        title={t("重做")}
        disabled={!toolbar.canRedo}
        onclick={() => { editor?.redo(); editor?.focus(); }}
      >
        <Redo2 size={17} strokeWidth={2} />
      </button>
      <span class="tool-sep" aria-hidden="true"></span>
      <button
        class={["tool-btn", { active: toolbar.marks.strong }]}
        type="button"
        tabindex="-1"
        aria-label={t("加粗")}
        aria-pressed={!!toolbar.marks.strong}
        onclick={() => { editor?.toggleMark("strong"); editor?.focus(); }}
      >
        <Bold size={17} strokeWidth={2.4} />
      </button>
      <button
        class={["tool-btn", { active: toolbar.marks.em }]}
        type="button"
        tabindex="-1"
        aria-label={t("斜体")}
        aria-pressed={!!toolbar.marks.em}
        onclick={() => { editor?.toggleMark("em"); editor?.focus(); }}
      >
        <Italic size={17} strokeWidth={2.1} />
      </button>
      <button
        class={["tool-btn", { active: toolbar.marks.underline }]}
        type="button"
        tabindex="-1"
        aria-label={t("下划线")}
        aria-pressed={!!toolbar.marks.underline}
        onclick={() => { editor?.toggleMark("underline"); editor?.focus(); }}
      >
        <Underline size={17} strokeWidth={2.1} />
      </button>
      <button
        class={["tool-btn", { active: toolbar.marks.strike }]}
        type="button"
        tabindex="-1"
        aria-label={t("删除线")}
        aria-pressed={!!toolbar.marks.strike}
        onclick={() => { editor?.toggleMark("strike"); editor?.focus(); }}
      >
        <Strikethrough size={17} strokeWidth={2.1} />
      </button>
      <span class="tool-sep" aria-hidden="true"></span>
      <button
        class={["tool-btn", { active: toolbar.marks.link || !!toolbar.linkHref }]}
        type="button"
        tabindex="-1"
        aria-label={t("链接")}
        onclick={() => editor?.requestLink()}
      >
        <Link2 size={17} strokeWidth={2} />
      </button>
      <button
        class="tool-btn"
        type="button"
        tabindex="-1"
        aria-label={t("插入图片")}
        disabled={uploading}
        onclick={() => openImagePicker()}
      >
        {#if uploading}
          <LoaderCircle class="spin" size={17} strokeWidth={2.1} />
        {:else}
          <ImagePlus size={17} strokeWidth={2} />
        {/if}
      </button>
    </div>
  {/if}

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

  <CommentsPanel
    open={commentsOpen}
    {slug}
    {article}
    refreshTick={commentsRefreshTick}
    onClose={() => (commentsOpen = false)}
    onCount={(count) => applyCommentsCount(count)}
    onChanged={() => refreshArticle({ silent: true })}
  />

  <MembersDialog
    open={membersOpen}
    {slug}
    onClose={() => {
      membersOpen = false;
      loadPendingRequests();
    }}
    onPendingCount={(count) => (pendingRequestsCount = count)}
    onChanged={() => {
      refreshArticle({ silent: true });
      loadPendingRequests();
    }}
  />

  <HistoryDialog
    open={historyOpen}
    {slug}
    {article}
    onClose={() => (historyOpen = false)}
    onRestored={() => {
      toast.success(t("已恢复到所选快照"));
      refreshArticle({ silent: false });
    }}
  />
</div>
