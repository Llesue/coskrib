<script>
  import { onMount, onDestroy } from "svelte";
  import { ArrowLeft, RotateCw } from "lucide-svelte";
  import { api, ApiError } from "../lib/api.js";
  import { truncateText } from "../lib/format.js";
  import { APP_VERSION_LABEL } from "../lib/version.js";
  import { toast } from "../lib/toast.svelte.js";
  import { t } from "../lib/i18n.svelte.js";
  import BareHeader from "./BareHeader.svelte";
  import LoadingScreen from "./LoadingScreen.svelte";
  import NotFoundPage from "./NotFoundPage.svelte";
  import PinGate from "./PinGate.svelte";
  import Workspace from "./Workspace.svelte";

  let { slug, me, navigate } = $props();

  let phase = $state("loading");
  let data = $state(null);
  let errorMessage = $state("");
  let headState = $state({ mode: "none" });
  let alive = true;

  onDestroy(() => {
    alive = false;
  });

  function setMeta(name, content) {
    let tag = document.head.querySelector(`meta[name="${name}"]`);
    if (!tag) {
      tag = document.createElement("meta");
      tag.setAttribute("name", name);
      document.head.appendChild(tag);
    }
    tag.setAttribute("content", content);
  }

  function headForState(state) {
    const article = state.article;
    headState = {
      mode: "article",
      slug: article.slug,
      text: state.document?.text ? state.document.text.replace(/\s+/g, " ").trim() : "",
      robots: article.visibility === "public" && article.indexable ? "index, follow, max-image-preview:large" : "noindex, nofollow",
    };
  }

  function applyPrivateHead() {
    headState = { mode: "private" };
  }

  $effect(() => {
    if (headState.mode === "article") {
      document.title = `/${headState.slug} · Coskrib`;
      const description = headState.text
        ? truncateText(headState.text, 150)
        : t("在 Coskrib 上与他人实时共同书写同一篇文档，所见即所得，匿名署名 AnonNNNN。");
      setMeta("description", description);
      setMeta("robots", headState.robots);
    } else if (headState.mode === "private") {
      document.title = t("私密文档 · Coskrib");
      setMeta("robots", "noindex, nofollow");
    }
  });

  async function load() {
    phase = "loading";
    errorMessage = "";
    try {
      const result = await api.fetchArticle(slug);
      if (!alive) return;
      data = result;
      phase = "ready";
      headForState(result);
    } catch (err) {
      if (!alive) return;
      if (err instanceof ApiError && err.code === "password_required") {
        phase = "gate";
        applyPrivateHead();
      } else if (err instanceof ApiError && err.code === "not_found") {
        phase = "notfound";
      } else if (err instanceof ApiError && err.code === "identity_required") {
        phase = "error";
        errorMessage = t("身份信息已失效，请刷新页面重新获取 Anon 名字。");
      } else {
        phase = "error";
        errorMessage = err?.message || t("打开文档失败，请稍后重试");
      }
    }
  }

  onMount(load);

  function handleRevoked() {
    data = null;
    phase = "gate";
    applyPrivateHead();
    toast.info(t("访问权限已更新，请重新输入密码进入"));
  }

  function handleDeleted() {
    toast.info(t("这篇文章已被 Owner 删除"));
    const mobileHome = typeof window !== "undefined" && window.matchMedia("(max-width: 720px)").matches;
    navigate(mobileHome ? "/library" : "/main", { replace: true });
  }

  function handleBanned(message) {
    data = null;
    errorMessage = message || t("你已被移出这篇文章，无法继续访问。");
    phase = "banned";
  }
</script>

{#if phase === "ready" && data}
  <Workspace slug={slug} me={me} initial={data} {navigate} onAccessRevoked={handleRevoked} onArticleDeleted={handleDeleted} onArticleBanned={handleBanned} />
{:else if phase === "gate"}
  <PinGate {slug} {navigate} onUnlocked={load} />
{:else if phase === "notfound"}
  <NotFoundPage {navigate} {slug} />
{:else if phase === "banned"}
  <div class="page-shell">
    <div class="ambient" aria-hidden="true"></div>
    <BareHeader {navigate} />
    <main class="center-page">
      <section class="state-card">
        <p class="kicker">ACCESS REMOVED</p>
        <h1 class="state-title">{t("已无法访问这张纸")}</h1>
        <p class="state-copy">{errorMessage}</p>
        <div class="state-actions">
          <button class="btn btn-ink btn-lg" type="button" onclick={() => navigate("/me")}>
            {t("个人设置")}
          </button>
          <button class="btn btn-ghost btn-lg" type="button" onclick={() => navigate("/main")}>
            <ArrowLeft size={17} strokeWidth={2} /> {t("回到 /main")}
          </button>
        </div>
      </section>
    </main>
  </div>
{:else if phase === "error"}
  <div class="page-shell">
    <div class="ambient" aria-hidden="true"></div>
    <BareHeader {navigate} />
    <main class="center-page">
      <section class="state-card">
        <p class="kicker">CONNECTION LOST</p>
        <h1 class="state-title">{t("没能打开这张纸")}</h1>
        <p class="state-copy">{errorMessage}</p>
        <div class="state-actions">
          <button class="btn btn-ink btn-lg" type="button" onclick={load}>
            <RotateCw size={17} strokeWidth={2} /> {t("重试")}
          </button>
          <button class="btn btn-ghost btn-lg" type="button" onclick={() => navigate("/main")}>
            <ArrowLeft size={17} strokeWidth={2} /> {t("回到 /main")}
          </button>
        </div>
        <p class="card-version">
          Coskrib · {APP_VERSION_LABEL} ·
          <a class="version-link" href="/privacy" onclick={(event) => { event.preventDefault(); navigate("/privacy"); }}>{t("隐私说明")}</a>
        </p>
      </section>
    </main>
  </div>
{:else}
  <LoadingScreen message={t("正在打开 /{slug}…", { slug })} />
{/if}
