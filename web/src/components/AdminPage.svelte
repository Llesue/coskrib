<script>
  import { onMount } from "svelte";
  import {
    AlertTriangle,
    ArrowLeft,
    Check,
    ChevronLeft,
    ChevronRight,
    ExternalLink,
    FileText,
    Languages,
    LayoutDashboard,
    LogOut,
    RefreshCw,
    RotateCcw,
    Save,
    Search,
    Settings,
    ShieldCheck,
    Trash2,
    Users,
  } from "lucide-svelte";
  import { api, ApiError } from "../lib/api.js";
  import { APP_VERSION_LABEL } from "../lib/version.js";
  import { t, dateLocale } from "../lib/i18n.svelte.js";
  import { currentLanguage, setLanguage } from "../lib/site.svelte.js";
  import { toast } from "../lib/toast.svelte.js";

  let { navigate } = $props();

  const LOG_LIMIT = 50;
  const ARTICLE_LIMIT = 20;
  const IDENTITY_LIMIT = 20;

  const TABS = [
    ["overview", "概览", LayoutDashboard],
    ["articles", "文稿管理", FileText],
    ["trash", "回收站", Trash2],
    ["identities", "身份", Users],
    ["logs", "日志", ShieldCheck],
    ["settings", "全站设置", Settings],
  ];

  let token = $state("");
  let authed = $state(false);
  let checking = $state(true);
  let error = $state("");
  let busy = $state(false);
  let tab = $state("overview");

  let overview = $state(null);
  let settings = $state({});
  let savedMessage = $state("");
  let settingsError = $state("");

  let logs = $state([]);
  let logEvents = $state([]);
  let logTotal = $state(0);
  let logsLoading = $state(false);
  let logQuery = $state("");
  let logEvent = $state("");
  let logSeverity = $state("");
  let logOffset = $state(0);

  let articles = $state([]);
  let articlesTotal = $state(0);
  let articlesLoading = $state(false);
  let articleQuery = $state("");
  let articleStatus = $state("active");
  let articleOffset = $state(0);
  let confirmDeleteSlug = $state("");

  let trash = $state([]);
  let trashLoading = $state(false);

  let identities = $state([]);
  let identitiesTotal = $state(0);
  let identitiesLoading = $state(false);
  let identityQuery = $state("");
  let identityOffset = $state(0);

  const accentPicker = $derived(
    /^#[0-9a-fA-F]{6}$/.test(settings["site.accent"] || "") ? settings["site.accent"] : "#c25430",
  );
  const activeTabTitle = $derived(TABS.find(([key]) => key === tab)?.[1] || "概览");

  $effect(() => {
    document.title = t("管理后台 · Coskrib");
  });

  onMount(() => {
    loadAll();
  });

  function handleAuthFailure(err) {
    if (err instanceof ApiError) {
      if (err.code === "admin_disabled") {
        error = t("站点管理员未启用：请在服务端配置环境变量 ADMIN_TOKEN 后重启。");
        authed = false;
      } else if (err.status === 401 || err.code === "admin_auth_required") {
        authed = false;
        error = "";
      } else {
        error = err.message || t("加载管理后台失败");
      }
    } else {
      error = t("加载管理后台失败");
    }
  }

  async function loadAll() {
    checking = true;
    error = "";
    try {
      overview = await api.adminOverview();
      const [settingsResult, logsResult, articlesResult, identitiesResult, trashResult] =
        await Promise.all([
          api.adminSettings(),
          api.adminLogs({ limit: LOG_LIMIT, offset: 0 }),
          api.adminArticles({ status: "active", limit: ARTICLE_LIMIT, offset: 0 }),
          api.adminIdentities({ limit: IDENTITY_LIMIT, offset: 0 }),
          api.adminTrash(),
        ]);
      settings = { ...settingsResult.settings };
      logs = logsResult.logs || [];
      logEvents = logsResult.events || [];
      logTotal = logsResult.total || 0;
      logOffset = 0;
      articles = articlesResult.articles || [];
      articlesTotal = articlesResult.total || 0;
      articleOffset = 0;
      articleStatus = "active";
      articleQuery = "";
      identities = identitiesResult.identities || [];
      identitiesTotal = identitiesResult.total || 0;
      identityOffset = 0;
      identityQuery = "";
      trash = trashResult.articles || [];
      authed = true;
      savedMessage = "";
      settingsError = "";
      confirmDeleteSlug = "";
    } catch (err) {
      handleAuthFailure(err);
    } finally {
      checking = false;
    }
  }

  async function refreshOverview() {
    try {
      overview = await api.adminOverview();
    } catch (err) {
      handleAuthFailure(err);
    }
  }

  async function handleLogin(event) {
    event.preventDefault();
    if (busy || !token.trim()) return;
    busy = true;
    error = "";
    try {
      await api.adminLogin(token.trim());
      token = "";
      await loadAll();
    } catch (err) {
      error = err instanceof ApiError ? err.message : t("登录失败");
    } finally {
      busy = false;
    }
  }

  async function handleLogout() {
    try {
      await api.adminLogout();
    } catch {
      // Ignore logout transport errors.
    }
    authed = false;
    overview = null;
    logs = [];
    articles = [];
    identities = [];
    trash = [];
    settings = {};
  }

  function validateSettings() {
    const name = String(settings["site.name"] || "").trim();
    if (!name) return t("站点名称不能为空");
    if (name.length > 64) return t("站点名称最多 64 个字符");
    const accent = String(settings["site.accent"] || "").trim();
    if (!/^#[0-9a-fA-F]{6}$/.test(accent)) return t("主题强调色需为 #RRGGBB");
    const logoUrl = String(settings["site.logo_url"] || "").trim();
    if (logoUrl && !logoUrl.startsWith("/") && !/^https?:\/\//i.test(logoUrl)) {
      return t("Logo 地址需为站点路径或 http(s) 链接");
    }
    const language = String(settings["site.language"] || "").trim();
    if (language !== "zh" && language !== "en") return t("默认语言只能是 zh 或 en");
    return "";
  }

  async function saveSettings() {
    if (busy) return;
    savedMessage = "";
    settingsError = validateSettings();
    if (settingsError) return;
    busy = true;
    try {
      const result = await api.adminPatchSettings({ ...settings });
      settings = { ...(result.settings || settings) };
      savedMessage = t("设置已保存");
      toast.success(t("设置已保存"));
    } catch (err) {
      if (err instanceof ApiError) {
        if (err.code === "invalid_setting" || err.code === "setting_too_long") {
          settingsError = err.message || t("全站设置值不合法");
        } else if (err.status === 401 || err.code === "admin_auth_required") {
          handleAuthFailure(err);
        } else {
          error = err.message || t("保存失败");
        }
      } else {
        error = t("保存失败");
      }
    } finally {
      busy = false;
    }
  }

  async function loadLogs() {
    logsLoading = true;
    try {
      const result = await api.adminLogs({
        limit: LOG_LIMIT,
        offset: logOffset,
        event: logEvent,
        severity: logSeverity,
        query: logQuery,
      });
      logs = result.logs || [];
      logTotal = result.total || 0;
      logEvents = result.events || logEvents;
    } catch (err) {
      handleAuthFailure(err);
    } finally {
      logsLoading = false;
    }
  }

  function applyLogFilters() {
    logOffset = 0;
    loadLogs();
  }

  function stepLogs(direction) {
    const next = logOffset + direction * LOG_LIMIT;
    if (next < 0 || next >= logTotal) return;
    logOffset = next;
    loadLogs();
  }

  async function loadArticles() {
    articlesLoading = true;
    try {
      const result = await api.adminArticles({
        query: articleQuery,
        status: articleStatus,
        limit: ARTICLE_LIMIT,
        offset: articleOffset,
      });
      articles = result.articles || [];
      articlesTotal = result.total || 0;
    } catch (err) {
      handleAuthFailure(err);
    } finally {
      articlesLoading = false;
    }
  }

  function applyArticleFilters() {
    articleOffset = 0;
    confirmDeleteSlug = "";
    loadArticles();
  }

  function stepArticles(direction) {
    const next = articleOffset + direction * ARTICLE_LIMIT;
    if (next < 0 || next >= articlesTotal) return;
    articleOffset = next;
    confirmDeleteSlug = "";
    loadArticles();
  }

  async function deleteArticle(slug) {
    if (busy) return;
    busy = true;
    try {
      await api.adminDeleteArticle(slug, slug);
      toast.success(t("已移入回收站：/{slug}", { slug }));
      confirmDeleteSlug = "";
      await Promise.all([loadArticles(), loadTrash(), refreshOverview()]);
    } catch (err) {
      if (err instanceof ApiError && (err.status === 401 || err.code === "admin_auth_required")) {
        handleAuthFailure(err);
      } else {
        toast.error(err?.message || t("删除失败"));
      }
    } finally {
      busy = false;
    }
  }

  async function loadTrash() {
    trashLoading = true;
    try {
      const result = await api.adminTrash();
      trash = result.articles || [];
    } catch (err) {
      handleAuthFailure(err);
    } finally {
      trashLoading = false;
    }
  }

  async function restoreArticle(slug) {
    if (busy) return;
    busy = true;
    try {
      await api.adminRestoreTrash(slug);
      toast.success(t("已恢复 /{slug}", { slug }));
      await Promise.all([loadTrash(), loadArticles(), refreshOverview()]);
    } catch (err) {
      if (err instanceof ApiError && (err.status === 401 || err.code === "admin_auth_required")) {
        handleAuthFailure(err);
      } else {
        toast.error(err?.message || t("恢复失败"));
      }
    } finally {
      busy = false;
    }
  }

  async function loadIdentities() {
    identitiesLoading = true;
    try {
      const result = await api.adminIdentities({
        query: identityQuery,
        limit: IDENTITY_LIMIT,
        offset: identityOffset,
      });
      identities = result.identities || [];
      identitiesTotal = result.total || 0;
    } catch (err) {
      handleAuthFailure(err);
    } finally {
      identitiesLoading = false;
    }
  }

  function applyIdentityFilters() {
    identityOffset = 0;
    loadIdentities();
  }

  function stepIdentities(direction) {
    const next = identityOffset + direction * IDENTITY_LIMIT;
    if (next < 0 || next >= identitiesTotal) return;
    identityOffset = next;
    loadIdentities();
  }

  function formatTime(ts) {
    if (!ts) return "—";
    try {
      return new Date(ts * 1000).toLocaleString(dateLocale(), { hour12: false });
    } catch {
      return String(ts);
    }
  }

  function formatBytes(bytes) {
    const value = Number(bytes) || 0;
    if (value < 1024) return `${value} B`;
    if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KB`;
    return `${(value / (1024 * 1024)).toFixed(1)} MB`;
  }

  function ownerLabel(item) {
    return item?.ownerNickname || item?.ownerAnonName || "—";
  }

  function pageLabel(offset, limit, total) {
    if (total <= 0) return "0 / 0";
    const start = offset + 1;
    const end = Math.min(total, offset + limit);
    return `${start}–${end} / ${total}`;
  }

  function logLabel(event) {
    const labels = {
      admin_login: "管理员登录",
      admin_login_failed: "管理员登录失败",
      article_created: "创建文章",
      article_claimed: "认领 Owner",
      article_deleted: "移入回收站",
      article_restored: "从回收站恢复",
      pin_failed: "密码尝试失败",
      pin_unlocked: "密码验证成功",
      pin_changed: "修改进入密码",
      settings_changed: "修改文章设置",
      member_removed: "移除成员",
      member_unbanned: "解除封禁",
      edit_requested: "申请编辑权限",
      edit_approved: "批准编辑申请",
      edit_rejected: "拒绝编辑申请",
      share_created: "创建分享链接",
      share_revoked: "撤销分享链接",
      share_opened: "打开分享链接",
      comment_added: "发表评论",
      comment_resolved: "处理评论",
      comment_deleted: "删除评论",
      snapshot_created: "保存快照",
      snapshot_restored: "恢复历史快照",
      snapshot_failed: "快照失败",
      recovery_code_generated: "生成恢复码",
      recovery_failed: "恢复码验证失败",
      owner_recovered: "通过恢复码恢复 Owner",
      pair_token_created: "生成配对码",
      device_paired: "新设备配对",
      device_revoked: "撤销设备",
      upload_added: "上传图片",
      upload_deleted: "删除图片",
      native_content_updated: "原生客户端更新内容",
      site_settings_changed: "修改全站设置",
    };
    return labels[event] ? t(labels[event], undefined, "log") : event;
  }
</script>

<div class="page-shell admin-page">
  <div class="ambient" aria-hidden="true"></div>
  <header class="bare-header">
    <a class="brand brand-link" href="/main" onclick={(event) => { event.preventDefault(); navigate("/main"); }}>
      <span class="brand-mark" aria-hidden="true"><span class="brand-glyph">Co</span><span class="brand-dot"></span></span>
    </a>
    <div class="bare-header-right">
      <button
        class="icon-btn bare-lang-btn"
        type="button"
        aria-label={t("切换界面语言")}
        title={t("切换界面语言")}
        onclick={() => setLanguage(currentLanguage() === "en" ? "zh" : "en")}
      >
        <Languages size={16} strokeWidth={2} />
      </button>
      {#if authed}
        <button class="btn btn-ghost btn-sm" type="button" onclick={loadAll} disabled={busy || checking}>
          <RefreshCw size={14} /> {t("刷新")}
        </button>
        <button class="btn btn-ghost btn-sm" type="button" onclick={handleLogout}><LogOut size={14} /> {t("退出")}</button>
      {/if}
    </div>
  </header>

  <main class="center-page admin-main">
    {#if checking}
      <section class="state-card"><p class="loading-text">{t("正在加载管理后台…")}</p></section>
    {:else if !authed}
      <section class="state-card">
        <p class="kicker">{t("ADMIN · 站点管理")}</p>
        <h1 class="state-title">{t("管理员登录")}</h1>
        <p class="state-copy">{t("输入服务端配置的")} <code class="inline-url">ADMIN_TOKEN</code>{t("。未配置该环境变量时管理后台不会开放。")}</p>
        <form class="admin-login-form" onsubmit={handleLogin}>
          <input
            class="slug-input"
            type="password"
            bind:value={token}
            placeholder="ADMIN_TOKEN"
            autocomplete="current-password"
            aria-label={t("管理员密钥")}
          />
          <button class="btn btn-ink" type="submit" disabled={busy || !token.trim()}>
            <ShieldCheck size={16} /> {busy ? t("验证中…") : t("登录")}
          </button>
        </form>
        {#if error}<p class="form-error" role="alert">{error}</p>{/if}
        <p class="card-version">Coskrib · {APP_VERSION_LABEL}</p>
      </section>
    {:else}
      {#if error}
        <p class="form-error admin-banner" role="alert">
          <AlertTriangle size={15} strokeWidth={2} /> {error}
          <button class="btn btn-ghost btn-sm" type="button" onclick={() => (error = "")}>{t("关闭")}</button>
        </p>
      {/if}

      <section class="state-card admin-card admin-head-card">
        <div class="admin-head-row">
          <div>
            <p class="kicker">{t("ADMIN · 站点管理")}</p>
            <h1 class="admin-title">{t(activeTabTitle)}</h1>
          </div>
          <span class="admin-version">Coskrib {APP_VERSION_LABEL}</span>
        </div>
        <nav class="admin-tabs" role="tablist" aria-label={t("管理后台分类")}>
          {#each TABS as [key, label, Icon] (key)}
            <button
              class={["admin-tab", { active: tab === key }]}
              type="button"
              role="tab"
              aria-selected={tab === key}
              onclick={() => (tab = key)}
            >
              <Icon size={15} strokeWidth={2} />
              <span>{t(label)}</span>
              {#if key === "trash" && overview?.trashed > 0}<em>{overview.trashed}</em>{/if}
            </button>
          {/each}
        </nav>
      </section>

      {#if tab === "overview"}
        <section class="state-card admin-card">
          <div class="admin-stats">
            <div><strong>{overview?.articles ?? 0}</strong><span>{t("文章")}</span></div>
            <div><strong>{overview?.trashed ?? 0}</strong><span>{t("回收站")}</span></div>
            <div><strong>{overview?.identities ?? 0}</strong><span>{t("身份")}</span></div>
            <div><strong>{overview?.attachments ?? 0}</strong><span>{t("附件")}</span></div>
            <div><strong>{overview?.comments ?? 0}</strong><span>{t("评论")}</span></div>
            <div><strong>{overview?.members ?? 0}</strong><span>{t("成员关系")}</span></div>
            <div><strong>{overview?.shares ?? 0}</strong><span>{t("有效分享")}</span></div>
            <div><strong>{overview?.snapshots ?? 0}</strong><span>{t("历史快照")}</span></div>
          </div>
          <div class="admin-quick-row">
            <div class="admin-storage">
              <span>{t("上传占用")}</span>
              <strong>{formatBytes(overview?.storageBytes)}</strong>
            </div>
            <div class="admin-quick-actions">
              <button class="btn btn-ghost btn-sm" type="button" onclick={() => (tab = "articles")}>
                <FileText size={14} /> {t("文稿管理")}
              </button>
              <button class="btn btn-ghost btn-sm" type="button" onclick={() => { tab = "trash"; loadTrash(); }}>
                <Trash2 size={14} /> {t("回收站")}
              </button>
              <button class="btn btn-ghost btn-sm" type="button" onclick={() => { tab = "identities"; loadIdentities(); }}>
                <Users size={14} /> {t("身份")}
              </button>
              <button class="btn btn-ghost btn-sm" type="button" onclick={() => { tab = "logs"; loadLogs(); }}>
                <ShieldCheck size={14} /> {t("日志")}
              </button>
            </div>
          </div>
        </section>
      {:else if tab === "articles"}
        <section class="state-card admin-card">
          <form class="admin-toolbar" onsubmit={(event) => { event.preventDefault(); applyArticleFilters(); }}>
            <label class="admin-search">
              <Search size={15} strokeWidth={2.1} aria-hidden="true" />
              <input
                type="search"
                bind:value={articleQuery}
                placeholder={t("搜索文稿地址…")}
                aria-label={t("搜索文稿地址")}
              />
            </label>
            <select
              class="admin-select"
              value={articleStatus}
              onchange={(event) => { articleStatus = event.currentTarget.value; applyArticleFilters(); }}
              aria-label={t("文稿状态")}
            >
              <option value="active">{t("有效文稿")}</option>
              <option value="trashed">{t("回收站")}</option>
              <option value="all">{t("全部")}</option>
            </select>
            <button class="btn btn-ink btn-sm" type="submit">{t("搜索")}</button>
            <button class="btn btn-ghost btn-sm" type="button" onclick={loadArticles} disabled={articlesLoading}>
              <RefreshCw size={14} /> {t("刷新")}
            </button>
            <span class="admin-count">{pageLabel(articleOffset, ARTICLE_LIMIT, articlesTotal)}</span>
          </form>
          {#if articlesLoading}
            <p class="field-hint">{t("正在加载文稿…")}</p>
          {:else if articles.length === 0}
            <p class="field-hint">{t("没有符合条件的文稿。")}</p>
          {:else}
            <div class="admin-log-wrap">
              <table class="admin-log-table admin-data-table">
                <thead>
                  <tr>
                    <th>{t("文稿地址")}</th>
                    <th>{t("状态")}</th>
                    <th>Owner</th>
                    <th>{t("成员 / 评论 / 附件")}</th>
                    <th>{t("时间")}</th>
                    <th>{t("操作")}</th>
                  </tr>
                </thead>
                <tbody>
                  {#each articles as item (item.slug)}
                    <tr class:trashed={!!item.deletedAt}>
                      <td>
                        {#if item.deletedAt}
                          <strong>/{item.slug}</strong>
                        {:else}
                          <a class="admin-link" href={`/${item.slug}`} onclick={(event) => { event.preventDefault(); navigate(`/${item.slug}`); }}>
                            /{item.slug} <ExternalLink size={12} strokeWidth={2} />
                          </a>
                        {/if}
                      </td>
                      <td>
                        <span class={["admin-badge", item.visibility]}>{item.visibility === "private" ? t("私密") : t("公开")}</span>
                        {#if item.locked}<span class="admin-badge warn">{t("已锁定")}</span>{/if}
                        {#if item.deletedAt}<span class="admin-badge danger">{t("回收站")}</span>{/if}
                      </td>
                      <td>{ownerLabel(item)}</td>
                      <td>{item.members} / {item.comments} / {item.attachments}</td>
                      <td class="admin-time">
                        {#if item.deletedAt}
                          {t("删除于 {time}", { time: formatTime(item.deletedAt) })}
                        {:else}
                          {t("更新于 {time}", { time: formatTime(item.updatedAt) })}
                        {/if}
                      </td>
                      <td class="admin-row-actions">
                        {#if item.deletedAt}
                          <button class="btn btn-ghost btn-sm" type="button" onclick={() => restoreArticle(item.slug)} disabled={busy}>
                            <RotateCcw size={13} /> {t("恢复")}
                          </button>
                        {:else if confirmDeleteSlug === item.slug}
                          <span class="admin-confirm-text">{t("确认移入回收站？")}</span>
                          <button class="btn btn-danger-ghost btn-sm" type="button" onclick={() => deleteArticle(item.slug)} disabled={busy}>
                            {t("确认删除")}
                          </button>
                          <button class="btn btn-ghost btn-sm" type="button" onclick={() => (confirmDeleteSlug = "")} disabled={busy}>
                            {t("取消")}
                          </button>
                        {:else}
                          <button class="btn btn-danger-ghost btn-sm" type="button" onclick={() => (confirmDeleteSlug = item.slug)} disabled={busy}>
                            <Trash2 size={13} /> {t("删除")}
                          </button>
                        {/if}
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
            <div class="admin-pagination">
              <button class="btn btn-ghost btn-sm" type="button" onclick={() => stepArticles(-1)} disabled={articleOffset <= 0 || articlesLoading}>
                <ChevronLeft size={14} /> {t("上一页")}
              </button>
              <span>{pageLabel(articleOffset, ARTICLE_LIMIT, articlesTotal)}</span>
              <button class="btn btn-ghost btn-sm" type="button" onclick={() => stepArticles(1)} disabled={articleOffset + ARTICLE_LIMIT >= articlesTotal || articlesLoading}>
                {t("下一页")} <ChevronRight size={14} />
              </button>
            </div>
          {/if}
        </section>
      {:else if tab === "trash"}
        <section class="state-card admin-card">
          <div class="admin-toolbar">
            <span class="admin-count">{t("回收站文稿（{count}）", { count: trash.length })}</span>
            <button class="btn btn-ghost btn-sm" type="button" onclick={loadTrash} disabled={trashLoading}>
              <RefreshCw size={14} /> {t("刷新")}
            </button>
          </div>
          {#if trashLoading}
            <p class="field-hint">{t("正在加载回收站…")}</p>
          {:else if trash.length === 0}
            <p class="field-hint">{t("回收站是空的。")}</p>
          {:else}
            <div class="admin-log-wrap">
              <table class="admin-log-table admin-data-table">
                <thead>
                  <tr>
                    <th>{t("文稿地址")}</th>
                    <th>{t("状态")}</th>
                    <th>Owner</th>
                    <th>{t("删除时间")}</th>
                    <th>{t("操作")}</th>
                  </tr>
                </thead>
                <tbody>
                  {#each trash as item (item.slug)}
                    <tr class="trashed">
                      <td><strong>/{item.slug}</strong></td>
                      <td>
                        <span class={["admin-badge", item.visibility]}>{item.visibility === "private" ? t("私密") : t("公开")}</span>
                        {#if item.locked}<span class="admin-badge warn">{t("已锁定")}</span>{/if}
                      </td>
                      <td>{item.ownerIdentityId ? item.ownerIdentityId.slice(0, 8) : "—"}</td>
                      <td class="admin-time">{formatTime(item.deletedAt)}</td>
                      <td class="admin-row-actions">
                        <button class="btn btn-ghost btn-sm" type="button" onclick={() => restoreArticle(item.slug)} disabled={busy}>
                          <RotateCcw size={13} /> {t("恢复")}
                        </button>
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </section>
      {:else if tab === "identities"}
        <section class="state-card admin-card">
          <form class="admin-toolbar" onsubmit={(event) => { event.preventDefault(); applyIdentityFilters(); }}>
            <label class="admin-search">
              <Search size={15} strokeWidth={2.1} aria-hidden="true" />
              <input
                type="search"
                bind:value={identityQuery}
                placeholder={t("搜索昵称、Anon 编号或身份 ID…")}
                aria-label={t("搜索身份")}
              />
            </label>
            <button class="btn btn-ink btn-sm" type="submit">{t("搜索")}</button>
            <button class="btn btn-ghost btn-sm" type="button" onclick={loadIdentities} disabled={identitiesLoading}>
              <RefreshCw size={14} /> {t("刷新")}
            </button>
            <span class="admin-count">{pageLabel(identityOffset, IDENTITY_LIMIT, identitiesTotal)}</span>
          </form>
          {#if identitiesLoading}
            <p class="field-hint">{t("正在加载身份…")}</p>
          {:else if identities.length === 0}
            <p class="field-hint">{t("没有符合条件的身份。")}</p>
          {:else}
            <div class="admin-log-wrap">
              <table class="admin-log-table admin-data-table">
                <thead>
                  <tr>
                    <th>{t("身份")}</th>
                    <th>{t("昵称")}</th>
                    <th>{t("创建 / 最近活跃")}</th>
                    <th>Owner</th>
                    <th>{t("加入文稿")}</th>
                    <th>{t("评论")}</th>
                    <th>ID</th>
                  </tr>
                </thead>
                <tbody>
                  {#each identities as item (item.identityId)}
                    <tr>
                      <td><strong>{item.anonName}</strong></td>
                      <td>{item.nickname || "—"}</td>
                      <td class="admin-time">{formatTime(item.createdAt)}<br />{formatTime(item.lastSeenAt)}</td>
                      <td>{item.ownedArticles}</td>
                      <td>{item.joinedArticles}</td>
                      <td>{item.comments}</td>
                      <td class="admin-mono" title={item.identityId}>{item.identityId.slice(0, 8)}…</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
            <div class="admin-pagination">
              <button class="btn btn-ghost btn-sm" type="button" onclick={() => stepIdentities(-1)} disabled={identityOffset <= 0 || identitiesLoading}>
                <ChevronLeft size={14} /> {t("上一页")}
              </button>
              <span>{pageLabel(identityOffset, IDENTITY_LIMIT, identitiesTotal)}</span>
              <button class="btn btn-ghost btn-sm" type="button" onclick={() => stepIdentities(1)} disabled={identityOffset + IDENTITY_LIMIT >= identitiesTotal || identitiesLoading}>
                {t("下一页")} <ChevronRight size={14} />
              </button>
            </div>
          {/if}
        </section>
      {:else if tab === "logs"}
        <section class="state-card admin-card">
          <form class="admin-toolbar" onsubmit={(event) => { event.preventDefault(); applyLogFilters(); }}>
            <label class="admin-search">
              <Search size={15} strokeWidth={2.1} aria-hidden="true" />
              <input
                type="search"
                bind:value={logQuery}
                placeholder={t("搜索事件、文稿、身份、IP 或详情…")}
                aria-label={t("搜索日志")}
              />
            </label>
            <select
              class="admin-select"
              value={logEvent}
              onchange={(event) => { logEvent = event.currentTarget.value; applyLogFilters(); }}
              aria-label={t("事件类型")}
            >
              <option value="">{t("全部事件")}</option>
              {#each logEvents as eventName (eventName)}
                <option value={eventName}>{logLabel(eventName)}</option>
              {/each}
            </select>
            <select
              class="admin-select"
              value={logSeverity}
              onchange={(event) => { logSeverity = event.currentTarget.value; applyLogFilters(); }}
              aria-label={t("严重级别")}
            >
              <option value="">{t("全部级别")}</option>
              <option value="info">{t("信息")}</option>
              <option value="warning">{t("警告")}</option>
              <option value="error">{t("错误")}</option>
            </select>
            <button class="btn btn-ink btn-sm" type="submit">{t("筛选")}</button>
            <button class="btn btn-ghost btn-sm" type="button" onclick={loadLogs} disabled={logsLoading}>
              <RefreshCw size={14} /> {t("刷新")}
            </button>
            <span class="admin-count">{pageLabel(logOffset, LOG_LIMIT, logTotal)}</span>
          </form>
          {#if logsLoading}
            <p class="field-hint">{t("正在加载日志…")}</p>
          {:else if logs.length === 0}
            <p class="field-hint">{t("没有符合条件的日志。")}</p>
          {:else}
            <div class="admin-log-wrap">
              <table class="admin-log-table">
                <thead>
                  <tr><th>{t("时间")}</th><th>{t("事件")}</th><th>{t("文章")}</th><th>{t("身份")}</th><th>IP</th><th>{t("详情")}</th></tr>
                </thead>
                <tbody>
                  {#each logs as item (item.id)}
                    <tr class={item.severity === "warning" ? "warning" : item.severity === "error" ? "error" : ""}>
                      <td>{formatTime(item.ts)}</td>
                      <td title={item.event}>{logLabel(item.event)}</td>
                      <td>{item.slug || "—"}</td>
                      <td>{item.actor || item.identityId || "—"}</td>
                      <td>{item.ip || "—"}</td>
                      <td>{item.detail}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
            <div class="admin-pagination">
              <button class="btn btn-ghost btn-sm" type="button" onclick={() => stepLogs(-1)} disabled={logOffset <= 0 || logsLoading}>
                <ChevronLeft size={14} /> {t("上一页")}
              </button>
              <span>{pageLabel(logOffset, LOG_LIMIT, logTotal)}</span>
              <button class="btn btn-ghost btn-sm" type="button" onclick={() => stepLogs(1)} disabled={logOffset + LOG_LIMIT >= logTotal || logsLoading}>
                {t("下一页")} <ChevronRight size={14} />
              </button>
            </div>
          {/if}
        </section>
      {:else if tab === "settings"}
        <section class="state-card admin-card">
          <h2 class="admin-subtitle">{t("品牌与外观")}</h2>
          <div class="admin-settings-grid">
            <label class="field">
              <span class="field-label">{t("站点名称")}</span>
              <input class="slug-input" type="text" maxlength="64" bind:value={settings["site.name"]} />
            </label>
            <label class="field">
              <span class="field-label">{t("站点标语")}</span>
              <input class="slug-input" type="text" maxlength="120" bind:value={settings["site.tagline"]} />
            </label>
            <label class="field">
              <span class="field-label">{t("页脚文字")}</span>
              <input class="slug-input" type="text" maxlength="200" bind:value={settings["site.footer"]} />
            </label>
            <label class="field">
              <span class="field-label">{t("Logo 地址（可选）")}</span>
              <input
                class="slug-input"
                type="text"
                maxlength="500"
                placeholder="/icon-192.png 或 https://…"
                bind:value={settings["site.logo_url"]}
              />
            </label>
            <div class="field admin-color-field">
              <span class="field-label">{t("主题强调色（CSS 颜色）")}</span>
              <div class="admin-color-row">
                <input
                  class="admin-color-picker"
                  type="color"
                  value={accentPicker}
                  oninput={(event) => (settings["site.accent"] = event.currentTarget.value)}
                  aria-label={t("选择主题强调色")}
                />
                <input class="slug-input" type="text" maxlength="7" bind:value={settings["site.accent"]} />
              </div>
            </div>
          </div>

          <h2 class="admin-subtitle admin-subtitle-spaced">{t("语言与隐私")}</h2>
          <div class="admin-settings-grid">
            <label class="field">
              <span class="field-label">{t("默认语言（zh / en）")}</span>
              <select class="admin-select" bind:value={settings["site.language"]}>
                <option value="zh">中文（zh）</option>
                <option value="en">English (en)</option>
              </select>
            </label>
            <label class="field admin-field-wide">
              <span class="field-label">{t("隐私联系信息")}</span>
              <input
                class="slug-input"
                type="text"
                maxlength="500"
                bind:value={settings["site.privacy_contact"]}
              />
            </label>
          </div>

          {#if settingsError}<p class="form-error" role="alert">{settingsError}</p>{/if}
          <div class="admin-actions">
            <button class="btn btn-ink" type="button" onclick={saveSettings} disabled={busy}>
              <Save size={15} /> {busy ? t("保存中…") : t("保存全站设置")}
            </button>
            {#if savedMessage}<span class="field-hint"><Check size={14} /> {savedMessage}</span>{/if}
          </div>
        </section>
      {/if}

      <div class="admin-back">
        <a class="md-link" href="/main" onclick={(event) => { event.preventDefault(); navigate("/main"); }}>
          <ArrowLeft size={14} /> {t("回到站点")}
        </a>
        <span class="app-version">Coskrib {APP_VERSION_LABEL}</span>
      </div>
    {/if}
  </main>
</div>
