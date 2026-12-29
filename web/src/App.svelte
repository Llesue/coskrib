<script>
  import { onMount, onDestroy } from "svelte";
  import { api } from "./lib/api.js";
  import { computeFingerprint } from "./lib/fingerprint.js";
  import LoadingScreen from "./components/LoadingScreen.svelte";
  import Toasts from "./components/Toasts.svelte";
  import NewArticlePage from "./components/NewArticlePage.svelte";
  import NotFoundPage from "./components/NotFoundPage.svelte";
  import ArticleView from "./components/ArticleView.svelte";

  let me = $state(null);
  let booting = $state(true);
  let bootError = $state("");
  let route = $state(parseLocation());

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
    const method = replace ? "replaceState" : "pushState";
    window.history[method](null, "", to);
    route = parseLocation();
    window.scrollTo({ top: 0, behavior: "instant" });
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
    } catch (err) {
      bootError = err?.message || "初始化匿名身份失败，请稍后重试";
    } finally {
      booting = false;
    }
  }

  onMount(() => {
    window.addEventListener("popstate", handlePopState);
    initIdentity();
  });

  onDestroy(() => {
    window.removeEventListener("popstate", handlePopState);
  });
</script>

{#if me}
  {#if route.kind === "new"}
    <NewArticlePage {navigate} initialSlug={route.initialSlug} />
  {:else if route.kind === "article"}
    {#key route.slug}
      <ArticleView slug={route.slug} {me} {navigate} />
    {/key}
  {:else}
    <NotFoundPage {navigate} invalid />
  {/if}
{:else}
  <LoadingScreen
    message="正在准备你的 Anon 名字…"
    error={booting ? "" : bootError}
    onRetry={initIdentity}
  />
{/if}

<Toasts />
