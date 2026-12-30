<script>
  import { onMount } from "svelte";
  import { Plus, RotateCcw, MoreHorizontal, Trash2, Clock, ArrowRight } from "lucide-svelte";
  import BrandMark from "./BrandMark.svelte";
  import { api, ApiError } from "../lib/api.js";
  import { t, dateLocale } from "../lib/i18n.svelte.js";
  import { toast } from "../lib/toast.svelte.js";
  import { activityLabel } from "../lib/activity.js";
  import { acquireBackGuard, releaseBackGuard } from "../lib/backstack.js";

  let { navigate, me = null } = $props();

  const host = typeof window !== "undefined" ? window.location.host : "domain.com";

  let articles = $state([]);
  let trash = $state([]);
  let events = $state([]);
  let loading = $state(true);
  let error = $state("");
  let address = $state("");
  let addressError = $state("");
  let panel = $state("");
  let busySlug = $state("");

  const sortedArticles = $derived.by(() => {
    const list = articles.slice();
    if (!list.some((item) => item.slug === "main")) {
      list.push({ slug: "main", updatedAt: 0, unread: false, isDefaultMain: true });
    }
    return list.sort((a, b) => {
      const mainFirst = Number(b.slug === "main") - Number(a.slug === "main");
      if (mainFirst !== 0) return mainFirst;
      return (b.updatedAt || 0) - (a.updatedAt || 0);
    });
  });

  function formatTime(ts) {
    if (!ts) return "";
    try {
      return new Date(ts * 1000).toLocaleString(dateLocale(), {
        month: "2-digit",
        day: "2-digit",
        hour: "2-digit",
        minute: "2-digit",
        hour12: false,
      });
    } catch {
      return String(ts);
    }
  }

  async function loadAll() {
    loading = true;
    error = "";
    try {
      const [listRes, trashRes, activityRes] = await Promise.allSettled([
        api.myArticles(),
        api.myTrash(),
        api.myActivity(),
      ]);
      if (listRes.status === "fulfilled") articles = listRes.value.articles || [];
      if (trashRes.status === "fulfilled") trash = trashRes.value.articles || [];
      if (activityRes.status === "fulfilled") events = activityRes.value.events || [];
      if (listRes.status === "rejected") throw listRes.reason;
    } catch (err) {
      error = err?.message || t("加载文稿失败");
    } finally {
      loading = false;
    }
  }

  function openPanel(name) {
    panel = name;
  }

  function resolveAddress(raw) {
    const value = raw.trim();
    if (!value) return { error: t("请输入文稿地址") };
    let url = null;
    try {
      if (/^https?:\/\//i.test(value) || value.startsWith("//")) {
        url = new URL(value.startsWith("//") ? `https:${value}` : value);
      } else if (/^[^/\s]+:\d+(?:\/|$)/.test(value) || /^[^/\s]+\.[^/\s]+(?:\/|$)/.test(value)) {
        url = new URL(`http://${value}`);
      }
    } catch {
      url = null;
    }
    if (url) {
      if (url.origin !== window.location.origin) {
        return { error: t("只能打开当前服务器的文稿，请先在设置里切换服务器") };
      }
      const clean = url.pathname.replace(/^\/+/, "").replace(/\/+$/, "").toLowerCase();
      if (!/^[a-z0-9][a-z0-9-]{1,47}$/.test(clean)) {
        return { error: t("请输入文稿地址，例如 test 或 /test") };
      }
      return { slug: clean, suffix: `${url.search}${url.hash}` };
    }
    let clean = value.replace(/^\/+/, "").replace(/\/+$/, "").toLowerCase();
    let suffix = "";
    const queryIndex = clean.indexOf("?");
    if (queryIndex >= 0) {
      suffix = clean.slice(queryIndex);
      clean = clean.slice(0, queryIndex);
    }
    if (!/^[a-z0-9][a-z0-9-]{1,47}$/.test(clean)) {
      return { error: t("请输入文稿地址，例如 test 或 /test") };
    }
    return { slug: clean, suffix };
  }

  function openAddress(event) {
    event.preventDefault();
    addressError = "";
    const result = resolveAddress(address);
    if (result.error) {
      addressError = result.error;
      return;
    }
    address = "";
    panel = "";
    navigate(`/${result.slug}${result.suffix || ""}`);
  }

  async function restore(slug) {
    if (busySlug) return;
    busySlug = slug;
    try {
      await api.restoreArticle(slug);
      toast.success(t("已恢复 /{slug}", { slug }));
      const [listRes, trashRes] = await Promise.all([api.myArticles(), api.myTrash()]);
      articles = listRes.articles || [];
      trash = trashRes.articles || [];
    } catch (err) {
      if (err instanceof ApiError && err.code === "owner_only") {
        toast.error(t("只有 Owner 可以恢复这篇文章"));
      } else {
        toast.error(err?.message || t("恢复失败"));
      }
    } finally {
      busySlug = "";
    }
  }

  $effect(() => {
    const isOpen = panel !== "";
    if (!isOpen) return;
    const id = acquireBackGuard(() => {
      panel = "";
    });
    return () => releaseBackGuard(id);
  });

  onMount(() => {
    loadAll();
  });

  $effect(() => {
    document.title = t("文稿 · Coskrib");
  });
</script>

<div class="page-shell library-shell">
  <div class="ambient" aria-hidden="true"></div>

  <main class="library-main">
    <header class="library-head">
      <div class="library-brand">
        <BrandMark word={false} />
        <div>
          <p class="kicker">{t("COSKRIB · 文稿")}</p>
          <h1>{t("文稿")}</h1>
        </div>
      </div>
      <button
        class="icon-btn"
        type="button"
        aria-label={t("更多操作")}
        title={t("更多操作")}
        onclick={() => openPanel(panel === "menu" ? "" : "menu")}
      >
        <MoreHorizontal size={18} strokeWidth={2} />
      </button>
    </header>
    <p class="library-server">{t("当前服务器")} · <code>{host}</code></p>

    <div class="library-tools">
      <form class="library-address-form" onsubmit={openAddress} novalidate>
        <input
          class="library-address-input"
          type="text"
          value={address}
          oninput={(event) => {
            address = event.currentTarget.value;
            addressError = "";
          }}
          placeholder={t("文稿地址，如 /test")}
          aria-label={t("文稿地址")}
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
        />
        <button class="library-address-open" type="submit">
          {t("打开")} <ArrowRight size={14} strokeWidth={2.2} />
        </button>
      </form>
      <button class="btn btn-ink library-new" type="button" onclick={() => navigate("/new")}>
        <Plus size={16} strokeWidth={2.4} /> {t("新建")}
      </button>
    </div>
    {#if addressError}
      <p class="form-error library-address-error" role="alert">{addressError}</p>
    {/if}

    {#if panel === "menu"}
      <div class="library-menu">
        <button type="button" onclick={() => openPanel("trash")}>
          <Trash2 size={15} strokeWidth={2} /> {t("回收站")} {#if trash.length > 0}<span>{trash.length}</span>{/if}
        </button>
        <button type="button" onclick={() => openPanel("activity")}>
          <Clock size={15} strokeWidth={2} /> {t("最近动态")}
        </button>
        <button type="button" onclick={() => { panel = ""; navigate("/privacy"); }}>
          {t("隐私说明")}
        </button>
      </div>
    {/if}

    {#if panel === "trash"}
      <section class="library-panel">
        <p class="library-panel-title">{t("回收站")}</p>
        {#if trash.length === 0}
          <p class="library-empty small">{t("回收站是空的。")}</p>
        {:else}
          <ul class="library-trash-list">
            {#each trash as item (item.slug)}
              <li>
                <div>
                  <strong>/{item.slug}</strong>
                  <span>{t("删除于 {time}", { time: formatTime(item.deletedAt) })}</span>
                </div>
                <button
                  class="btn btn-ghost btn-sm"
                  type="button"
                  disabled={busySlug === item.slug}
                  onclick={() => restore(item.slug)}
                >
                  <RotateCcw size={14} strokeWidth={2} /> {t("恢复")}
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    {/if}

    {#if panel === "activity"}
      <section class="library-panel">
        <p class="library-panel-title">{t("最近动态")}</p>
        {#if events.length === 0}
          <p class="library-empty small">{t("还没有协作动态。")}</p>
        {:else}
          <ul class="library-activity-list">
            {#each events.slice(0, 20) as item, index (`${item.ts}-${index}`)}
              <li>
                <span>{activityLabel(item.event)}</span>
                <span class="library-muted">
                  {#if item.slug}<button type="button" class="library-slug-link" onclick={() => navigate(`/${item.slug}`)}>/{item.slug}</button> · {/if}{formatTime(item.ts)}
                </span>
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    {/if}

    <section class="library-list-card" aria-label={t("文稿")}>
      {#if loading}
        <p class="library-empty">{t("正在加载你的文章…")}</p>
      {:else if error}
        <p class="form-error" role="alert">{error}</p>
      {:else if sortedArticles.length === 0}
        <div class="library-empty">
          <p>{t("还没有文稿。")}</p>
          <p class="small">{t("新建一篇文稿，或在上方输入文稿地址打开。")}</p>
        </div>
      {:else}
        <ul class="library-list">
          {#each sortedArticles as item (item.slug)}
            <li>
              <button type="button" class="library-item" onclick={() => navigate(`/${item.slug}`)}>
                <span class="library-item-main">
                  <span class="library-item-slug">/{item.slug}</span>
                  {#if item.unread}<span class="library-unread" aria-label={t("有新更新")}></span>{/if}
                </span>
                {#if !item.isDefaultMain}
                  <span class="library-item-time">{t("更新于 {time}", { time: formatTime(item.updatedAt) })}</span>
                {/if}
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  </main>
</div>
