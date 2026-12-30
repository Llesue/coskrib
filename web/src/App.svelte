<script>
  import { onMount, onDestroy, tick } from "svelte";
  import { api } from "./lib/api.js";
  import { computeFingerprint } from "./lib/fingerprint.js";
  import LoadingScreen from "./components/LoadingScreen.svelte";
  import Toasts from "./components/Toasts.svelte";
  import NewArticlePage from "./components/NewArticlePage.svelte";
  import PrivacyPage from "./components/PrivacyPage.svelte";
  import AdminPage from "./components/AdminPage.svelte";
  import NotFoundPage from "./components/NotFoundPage.svelte";
  import ArticleView from "./components/ArticleView.svelte";
  import MePage from "./components/MePage.svelte";
  import LibraryPage from "./components/LibraryPage.svelte";
  import { toast } from "./lib/toast.svelte.js";
  import { t } from "./lib/i18n.svelte.js";
  import { prepareNavigation } from "./lib/backstack.js";

  let me = $state(null);
  let booting = $state(true);
  let bootError = $state("");
  let route = $state(parseLocation());
  let showLoader = $state(true);
  let loaderLeaving = $state(false);
  let contentReady = $state(false);
  let loaderTimer = null;
  let revealStarted = false;

  function parseLocation() {
    const { pathname, search } = window.location;
    const path = pathname.replace(/\/+$/, "") || "/";
    if (path === "/") {
      window.history.replaceState(null, "", "/main");
      return { kind: "article", slug: "main" };
    }
    if (path === "/new") {
      return { kind: "new", initialSlug: new URLSearchParams(search).get("slug") || "" };
    }
    if (path === "/privacy") {
      return { kind: "privacy" };
    }
    if (path === "/admin") {
      return { kind: "admin" };
    }
    if (path === "/me") {
      return { kind: "me" };
    }
    if (path === "/library") {
      return { kind: "library" };
    }
    const match = path.match(/^\/([^/]+)$/);
    if (match) {
      let slug = match[1];
      try {
        slug = decodeURIComponent(slug);
      } catch {
        return { kind: "invalid", slug: "" };
      }
      if (/^[a-z0-9][a-z0-9-]{1,47}$/.test(slug)) {
        return { kind: "article", slug };
      }
      return { kind: "invalid", slug: slug.slice(0, 48) };
    }
    return { kind: "invalid", slug: "" };
  }

  function navigate(to, { replace = false } = {}) {
    const current = `${window.location.pathname}${window.location.search}`;
    const hadGuard = prepareNavigation();
    if (replace) {
      window.history.replaceState(window.history.state ?? null, "", to);
    } else if (hadGuard) {
      window.history.replaceState({ from: current }, "", to);
    } else {
      window.history.pushState({ from: current }, "", to);
    }
    route = parseLocation();
    window.scrollTo({ top: 0, behavior: "instant" });
  }

  async function revealApp() {
    if (revealStarted) return;
    revealStarted = true;
    await tick();
    requestAnimationFrame(() => {
      contentReady = true;
      loaderLeaving = true;
      const reduce = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
      loaderTimer = setTimeout(() => {
        loaderTimer = null;
        showLoader = false;
      }, reduce ? 0 : 240);
    });
  }

  function handlePopState() {
    route = parseLocation();
  }

  async function initIdentity() {
    booting = true;
    bootError = "";
    try {
      const fingerprint = computeFingerprint();
      const result = await api.identify(fingerprint);
      me = result;
      const params = new URLSearchParams(window.location.search);
      const pairToken = params.get("pair");
      const shareToken = params.get("share");
      if (pairToken || shareToken) {
        try {
          if (pairToken) {
            const exchanged = await api.exchangePair(pairToken);
            toast.success(t("已配对为 /{slug} 的 Owner 设备", { slug: exchanged.slug }));
            window.history.replaceState(null, "", `/${exchanged.slug}`);
          } else {
            const exchanged = await api.exchangeShare(shareToken);
            toast.success(
              exchanged.role === "comment"
                ? t("已通过评论分享链接进入 /{slug}", { slug: exchanged.slug })
                : t("已通过只读分享链接进入 /{slug}", { slug: exchanged.slug }),
            );
            window.history.replaceState(null, "", `/${exchanged.slug}`);
          }
        } catch (err) {
          toast.error(err?.message || t("配对或分享链接无效"));
          const match = window.location.pathname.match(/^\/([^/]+)/);
          const slug = match ? match[1] : "main";
          window.history.replaceState(null, "", `/${slug}`);
        }
        route = parseLocation();
      }
    } catch (err) {
      bootError = err?.message || t("初始化匿名身份失败，请稍后重试");
    } finally {
      booting = false;
      if (me) revealApp();
    }
  }

  onMount(() => {
    window.addEventListener("popstate", handlePopState);
    initIdentity();
  });

  onDestroy(() => {
    window.removeEventListener("popstate", handlePopState);
    if (loaderTimer) clearTimeout(loaderTimer);
  });
</script>

{#if me}
  <div class={["route-stage", { "is-ready": contentReady }]}>
    {#if route.kind === "new"}
      <NewArticlePage {navigate} initialSlug={route.initialSlug} />
    {:else if route.kind === "privacy"}
      <PrivacyPage {navigate} />
    {:else if route.kind === "admin"}
      <AdminPage {navigate} />
    {:else if route.kind === "me"}
      <MePage {navigate} {me} onProfileUpdated={(next) => (me = next)} />
    {:else if route.kind === "library"}
      <LibraryPage {navigate} {me} onProfileUpdated={(next) => (me = next)} />
    {:else if route.kind === "article"}
      {#key route.slug}
        <ArticleView slug={route.slug} {me} {navigate} />
      {/key}
    {:else}
      <NotFoundPage {navigate} invalid />
    {/if}
  </div>
{/if}

{#if showLoader}
  <div class={["app-loader", { "is-leaving": loaderLeaving }]} aria-hidden={loaderLeaving}>
    <LoadingScreen
      message={t("正在准备你的 Anon 名字…")}
      error={me ? "" : booting ? "" : bootError}
      onRetry={initIdentity}
    />
  </div>
{/if}

<Toasts />
