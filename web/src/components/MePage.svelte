<script>
  import { onMount } from "svelte";
  import {
    ArrowLeft,
    ArrowUpRight,
    ImagePlus,
    Pin,
    RefreshCw,
    RotateCcw,
    Search,
    Star,
    Trash2,
    User,
  } from "lucide-svelte";
  import { api, ApiError } from "../lib/api.js";
  import { anonColor, anonInitials, anonNumberFromName } from "../lib/format.js";
  import { toast } from "../lib/toast.svelte.js";
  import { APP_VERSION_LABEL } from "../lib/version.js";
  import { t, dateLocale } from "../lib/i18n.svelte.js";
  import BareHeader from "./BareHeader.svelte";
  import { acquireBackGuard, releaseBackGuard } from "../lib/backstack.js";

  let { navigate, me = null, onProfileUpdated } = $props();

  const host = typeof window !== "undefined" ? window.location.host : "domain.com";

  let profile = $state(me ? { ...me } : null);
  let nickname = $state(me?.nickname || "");
  let articles = $state([]);
  let trash = $state([]);
  let events = $state([]);
  let loading = $state(true);
  let error = $state("");
  let search = $state("");
  let tab = $state("all");
  let savingProfile = $state(false);
  let uploadingAvatar = $state(false);
  let avatarInput = $state(null);
  let recoverSlug = $state("");
  let recoverCode = $state("");
  let recovering = $state(false);
  let editingProfile = $state(false);
  let showRecover = $state(false);

  const ownerCount = $derived(articles.filter((item) => item.role === "owner").length);
  const favoriteCount = $derived(articles.filter((item) => item.favorite).length);
  const joinedCount = $derived(articles.length);

  const filtered = $derived.by(() => {
    const q = search.trim().toLowerCase();
    return articles
      .filter((item) => {
        if (tab === "created") return item.role === "owner";
        if (tab === "joined") return item.role !== "owner";
        if (tab === "favorite") return item.favorite;
        if (tab === "pinned") return item.pinned;
        return true;
      })
      .filter((item) => !q || item.slug.toLowerCase().includes(q))
      .sort((a, b) => Number(b.pinned) - Number(a.pinned) || Number(b.favorite) - Number(a.favorite) || (b.lastOpenedAt || b.updatedAt) - (a.lastOpenedAt || a.updatedAt));
  });

  const displayName = $derived(
    profile?.nickname || profile?.anonName || "Anon",
  );

  function formatTime(ts) {
    if (!ts) return t("从未");
    try {
      return new Date(ts * 1000).toLocaleString(dateLocale(), { hour12: false });
    } catch {
      return String(ts);
    }
  }

  async function loadAll() {
    loading = true;
    error = "";
    try {
      const [profileRes, listRes, trashRes, activityRes] = await Promise.allSettled([
        api.profile(),
        api.myArticles(),
        api.myTrash(),
        api.myActivity(),
      ]);
      if (profileRes.status === "fulfilled") {
        profile = profileRes.value;
        nickname = profile?.nickname || "";
        onProfileUpdated?.(profile);
      }
      if (listRes.status === "fulfilled") articles = listRes.value.articles || [];
      if (trashRes.status === "fulfilled") trash = trashRes.value.articles || [];
      if (activityRes.status === "fulfilled") events = activityRes.value.events || [];
      if (listRes.status === "rejected") throw listRes.reason;
    } catch (err) {
      error = err?.message || t("加载个人设置失败");
    } finally {
      loading = false;
    }
  }

  async function reloadArticles() {
    const res = await api.myArticles();
    articles = res.articles || [];
  }

  async function saveNickname(event) {
    event.preventDefault();
    if (savingProfile) return;
    savingProfile = true;
    try {
      const value = nickname.trim();
      const next = await api.patchProfile({ nickname: value || null });
      profile = next;
      nickname = next.nickname || "";
      onProfileUpdated?.(next);
      toast.success(value ? t("昵称已保存") : t("已切回匿名名称"));
    } catch (err) {
      toast.error(err?.message || t("保存昵称失败"));
    } finally {
      savingProfile = false;
    }
  }

  async function handleAvatar(event) {
    const file = event.currentTarget.files?.[0];
    event.currentTarget.value = "";
    if (!file) return;
    if (!["image/png", "image/jpeg", "image/gif", "image/webp"].includes(file.type)) {
      toast.error(t("仅支持 PNG、JPG、GIF、WebP 头像"));
      return;
    }
    uploadingAvatar = true;
    try {
      const result = await api.uploadAvatar(file);
      const next = await api.profile();
      profile = next;
      onProfileUpdated?.(next);
      toast.success(t("头像已更新"));
      if (!result?.avatarUrl) throw new Error("missing avatar");
    } catch (err) {
      toast.error(err?.message || t("头像上传失败"));
    } finally {
      uploadingAvatar = false;
    }
  }

  async function toggleFlag(item, field) {
    try {
      const next = await api.patchMyArticle(item.slug, { [field]: !item[field] });
      articles = articles.map((entry) =>
        entry.slug === item.slug
          ? { ...entry, favorite: next.favorite, pinned: next.pinned }
          : entry,
      );
    } catch (err) {
      toast.error(err?.message || t("操作失败"));
    }
  }

  async function restore(slug) {
    try {
      await api.restoreArticle(slug);
      toast.success(t("已恢复 /{slug}", { slug }));
      trash = trash.filter((item) => item.slug !== slug);
      await reloadArticles();
    } catch (err) {
      if (err instanceof ApiError && err.code === "owner_only") {
        toast.error(t("只有 Owner 可以恢复这篇文章"));
      } else {
        toast.error(err?.message || t("恢复失败"));
      }
    }
  }

  async function recoverOwner(event) {
    event.preventDefault();
    const slug = recoverSlug.trim().replace(/^\/+/, "");
    const code = recoverCode.trim();
    if (!slug || !code || recovering) return;
    recovering = true;
    try {
      const result = await api.recoverOwner(slug, code);
      toast.success(t("已恢复 /{slug} 的 Owner 权限", { slug: result.slug || slug }));
      recoverCode = "";
      navigate(`/${result.slug || slug}`);
    } catch (err) {
      if (err instanceof ApiError && err.code === "too_many_attempts") {
        toast.error(t("尝试次数过多，请稍后再试"));
      } else if (err instanceof ApiError && err.code === "invalid_recovery_code") {
        toast.error(t("恢复码不正确或已失效"));
      } else {
        toast.error(err?.message || t("恢复失败"));
      }
    } finally {
      recovering = false;
    }
  }

  $effect(() => {
    document.title = t("个人设置 · Coskrib");
  });

  $effect(() => {
    if (!editingProfile) return;
    const id = acquireBackGuard(() => {
      editingProfile = false;
    });
    return () => releaseBackGuard(id);
  });

  $effect(() => {
    if (!showRecover) return;
    const id = acquireBackGuard(() => {
      showRecover = false;
    });
    return () => releaseBackGuard(id);
  });

  function goBack() {
    const from = window.history.state?.from;
    if (
      typeof from === "string" &&
      from.startsWith("/") &&
      !from.startsWith("/me") &&
      window.history.length > 1
    ) {
      window.history.back();
      return;
    }
    navigate("/library");
  }

  onMount(() => {
    loadAll();
  });
</script>

<div class="page-shell me-shell">
  <div class="ambient" aria-hidden="true"></div>
  <BareHeader {navigate} />

  <main class="me-page">
    <section class={["me-header-card", "me-profile-card", { editing: editingProfile }]}>
      <div class="me-profile-row">
        <div
          class="me-avatar"
          style:background-color={anonColor(profile?.anonNumber ?? anonNumberFromName(profile?.anonName))}
        >
          {#if profile?.avatarUrl}
            <img src={profile.avatarUrl} alt={t("头像")} />
          {:else}
            <span>{anonInitials(profile?.anonName || me?.anonName || displayName)}</span>
          {/if}
        </div>
        <div class="me-profile-copy">
          <p class="kicker">{t("MY COSKRIB · 个人设置")}</p>
          <h1 class="me-title">{displayName}</h1>
          <p class="me-sub">
            {profile?.anonName || me?.anonName || "Anon"}
            {#if profile?.nickname}
              · {t("自定义昵称")}
            {/if}
          </p>
        </div>
        <button
          class="btn btn-ghost btn-sm me-edit-toggle"
          type="button"
          onclick={() => (editingProfile = !editingProfile)}
        >
          {editingProfile ? t("完成") : t("编辑资料")}
        </button>
        <div class="me-profile-actions">
          <button
            class="btn btn-ghost btn-sm"
            type="button"
            onclick={() => avatarInput?.click()}
            disabled={uploadingAvatar}
          >
            <ImagePlus size={15} strokeWidth={2} />
            {uploadingAvatar ? t("上传中…") : t("更换头像")}
          </button>
          <input
            bind:this={avatarInput}
            class="sr-only"
            type="file"
            accept="image/png,image/jpeg,image/gif,image/webp"
            onchange={handleAvatar}
          />
        </div>
      </div>

      <div class="me-mobile-meta">
        <p class="me-server-line">{t("当前服务器")} · <code>{host}</code></p>
        <div class="me-mobile-stats">
          <div><strong>{joinedCount}</strong><span>{t("加入文稿")}</span></div>
          <div><strong>{ownerCount}</strong><span>Owner</span></div>
          <div><strong>{favoriteCount}</strong><span>{t("收藏")}</span></div>
        </div>
      </div>

      <form class={["me-nickname-form", { open: editingProfile }]} onsubmit={saveNickname}>
        <label class="field-label" for="me-nickname">{t("昵称（留空使用 {anon}）", { anon: profile?.anonName || "Anon" })}</label>
        <div class="me-nickname-row">
          <input
            id="me-nickname"
            class="me-input"
            type="text"
            maxlength="32"
            value={nickname}
            oninput={(event) => (nickname = event.currentTarget.value)}
            placeholder={profile?.anonName || "Anon"}
            autocomplete="off"
          />
          <button class="btn btn-ink btn-sm" type="submit" disabled={savingProfile}>
            {savingProfile ? t("保存中…") : t("保存昵称")}
          </button>
        </div>
      </form>
    </section>

    <section class="me-card me-articles-card">
      <div class="me-toolbar">
        <div class="me-search">
          <Search size={15} strokeWidth={2.1} />
          <input
            type="search"
            placeholder={t("搜索文稿地址…")}
            value={search}
            oninput={(event) => (search = event.currentTarget.value)}
            aria-label={t("搜索我的文章")}
          />
        </div>
        <div class="me-tabs" role="tablist" aria-label={t("筛选")}>
          {#each [["all", t("全部")], ["created", t("我创建的")], ["joined", t("我加入的")], ["favorite", t("收藏")], ["pinned", t("置顶")]] as [key, label] (key)}
            <button
              class={["me-tab", { active: tab === key }]}
              type="button"
              role="tab"
              aria-selected={tab === key}
              onclick={() => (tab = key)}
            >{label}</button>
          {/each}
        </div>
        <button class="icon-btn" type="button" aria-label={t("刷新列表")} title={t("刷新")} onclick={loadAll}>
          <RefreshCw size={15} strokeWidth={2} />
        </button>
      </div>

      {#if error}
        <p class="form-error" role="alert">{error}</p>
      {/if}

      {#if loading}
        <p class="me-empty">{t("正在加载你的文章…")}</p>
      {:else if filtered.length === 0}
        <div class="me-empty">
          <p>{t("还没有符合条件的文章。")}</p>
          <button class="btn btn-ink btn-sm" type="button" onclick={() => navigate("/new")}>{t("新建一篇")}</button>
        </div>
      {:else}
        <ul class="me-list">
          {#each filtered as item (item.slug)}
            <li class={["me-item", { unread: item.unread }]}>
              <div class="me-item-main">
                <button class="me-slug" type="button" onclick={() => navigate(`/${item.slug}`)}>
                  /{item.slug}
                  {#if item.unread}<span class="me-dot" title={t("有新更新")}></span>{/if}
                </button>
                <div class="me-meta">
                  <span class="me-badge role-{item.role}">{item.role === "owner" ? "Owner" : t("成员")}</span>
                  <span>{item.favorite ? t("已收藏") : ""}</span>
                  {#if item.pinned}<span>{t("已置顶")}</span>{/if}
                  <span>{t("最近更新 {time}", { time: formatTime(item.updatedAt) })}</span>
                  <span>{t("上次打开 {time}", { time: formatTime(item.lastOpenedAt) })}</span>
                </div>
              </div>
              <div class="me-item-actions">
                <button
                  class={["icon-btn", { active: item.favorite }]}
                  type="button"
                  aria-label={item.favorite ? t("取消收藏") : t("收藏", undefined, "action")}
                  title={item.favorite ? t("取消收藏") : t("收藏", undefined, "action")}
                  onclick={() => toggleFlag(item, "favorite")}
                >
                  <Star size={16} strokeWidth={2} fill={item.favorite ? "currentColor" : "none"} />
                </button>
                <button
                  class={["icon-btn", { active: item.pinned }]}
                  type="button"
                  aria-label={item.pinned ? t("取消置顶") : t("置顶", undefined, "action")}
                  title={item.pinned ? t("取消置顶") : t("置顶", undefined, "action")}
                  onclick={() => toggleFlag(item, "pinned")}
                >
                  <Pin size={16} strokeWidth={2} fill={item.pinned ? "currentColor" : "none"} />
                </button>
                <button class="btn btn-ghost btn-sm" type="button" onclick={() => navigate(`/${item.slug}`)}>
                  {t("打开")} <ArrowUpRight size={14} strokeWidth={2} />
                </button>
              </div>
            </li>
          {/each}
        </ul>
      {/if}
    </section>

    <div class="me-columns">
      <section class="me-card">
        <div class="me-card-head">
          <h2><Trash2 size={16} strokeWidth={2} /> {t("回收站")}</h2>
          <span class="me-muted">{t("删除的文章保留 30 天，可在此期间恢复")}</span>
        </div>
        {#if trash.length === 0}
          <p class="me-empty small">{t("回收站是空的。")}</p>
        {:else}
          <ul class="me-trash-list">
            {#each trash as item (item.slug)}
              <li>
                <div>
                  <strong>/{item.slug}</strong>
                  <span class="me-muted">{t("删除于 {time}", { time: formatTime(item.deletedAt) })}</span>
                </div>
                <button class="btn btn-ghost btn-sm" type="button" onclick={() => restore(item.slug)}>
                  <RotateCcw size={14} strokeWidth={2} /> {t("恢复")}
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </section>

      <section class="me-card">
        <div class="me-card-head">
          <h2><User size={16} strokeWidth={2} /> {t("最近动态")}</h2>
        </div>
        {#if events.length === 0}
          <p class="me-empty small">{t("还没有协作动态。")}</p>
        {:else}
          <ul class="me-activity-list">
            {#each events.slice(0, 10) as item, index (`${item.ts}-${index}`)}
              <li>
                <span class="me-activity-event">{item.event}</span>
                <span class="me-muted">
                  {item.slug ? `/${item.slug} · ` : ""}{formatTime(item.ts)}
                </span>
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    </div>

    <button
      class="btn btn-ghost btn-sm me-recover-toggle"
      type="button"
      onclick={() => (showRecover = !showRecover)}
    >
      {showRecover ? t("收起") : t("找回 Owner 权限")}
    </button>

    <section class={["me-card", "me-recover-card", { open: showRecover }]}>
      <div class="me-card-head">
        <h2><User size={16} strokeWidth={2} /> {t("通过恢复码找回 Owner")}</h2>
        <span class="me-muted">{t("在其他设备或清除 Cookie 后，用 Owner 恢复码重新获得管理权限")}</span>
      </div>
      <form class="me-recover-form" onsubmit={recoverOwner}>
        <input
          class="me-input"
          type="text"
          placeholder={t("文稿地址，例如 my-doc")}
          value={recoverSlug}
          oninput={(event) => (recoverSlug = event.currentTarget.value)}
          aria-label={t("要恢复的文稿地址")}
          autocomplete="off"
        />
        <input
          class="me-input"
          type="text"
          placeholder={t("恢复码，例如 ABCD-EF01-2345-6789-ABCD")}
          value={recoverCode}
          oninput={(event) => (recoverCode = event.currentTarget.value)}
          aria-label={t("Owner 恢复码")}
          autocomplete="off"
        />
        <button class="btn btn-ink btn-sm" type="submit" disabled={recovering || !recoverSlug.trim() || !recoverCode.trim()}>
          {recovering ? t("恢复中…") : t("恢复 Owner 权限")}
        </button>
      </form>
    </section>

    <div class="me-foot">
      <button class="btn btn-ghost btn-sm me-back-btn" type="button" onclick={goBack}>
        <ArrowLeft size={14} strokeWidth={2} /> {t("返回上一页")}
      </button>
      <span class="app-version">{APP_VERSION_LABEL}</span>
    </div>
  </main>
</div>
