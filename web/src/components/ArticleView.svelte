<script>
  import { onMount, onDestroy } from "svelte";
  import { ArrowLeft, RotateCw } from "lucide-svelte";
  import { api, ApiError } from "../lib/api.js";
  import { truncateText } from "../lib/format.js";
  import { APP_VERSION_LABEL } from "../lib/version.js";
  import { toast } from "../lib/toast.svelte.js";
  import BareHeader from "./BareHeader.svelte";
  import LoadingScreen from "./LoadingScreen.svelte";
  import NotFoundPage from "./NotFoundPage.svelte";
  import PinGate from "./PinGate.svelte";
  import Workspace from "./Workspace.svelte";

  let { slug, me, navigate } = $props();

  let phase = $state("loading");
  let data = $state(null);
  let errorMessage = $state("");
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

  function applyHead({ title, description, robots }) {
    document.title = title;
    if (description !== undefined) setMeta("description", description);
    if (robots !== undefined) setMeta("robots", robots);
  }

  function headForState(state) {
    const article = state.article;
    const description = state.document?.text
      ? truncateText(state.document.text.replace(/\s+/g, " ").trim(), 150)
      : "在 Writer 上与他人实时共同书写同一篇文档，所见即所得，匿名署名 AnonNNNN。";
    applyHead({
      title: `/${article.slug} · Writer`,
      description: description || undefined,
      robots: article.visibility === "public" && article.indexable ? "index, follow, max-image-preview:large" : "noindex, nofollow",
    });
  }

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
        applyHead({ title: "私密文档 · Writer", robots: "noindex, nofollow" });
      } else if (err instanceof ApiError && err.code === "not_found") {
        phase = "notfound";
      } else if (err instanceof ApiError && err.code === "identity_required") {
        phase = "error";
        errorMessage = "身份信息已失效，请刷新页面重新获取 Anon 名字。";
      } else {
        phase = "error";
        errorMessage = err?.message || "打开文档失败，请稍后重试";
      }
    }
  }

  onMount(load);

  function handleRevoked() {
    data = null;
    phase = "gate";
    applyHead({ title: "私密文档 · Writer", robots: "noindex, nofollow" });
    toast.info("访问权限已更新，请重新输入密码进入");
  }

  function handleDeleted() {
    toast.info("这篇文章已被 Owner 删除");
    navigate("/main", { replace: true });
  }
</script>

{#if phase === "ready" && data}
  <Workspace slug={slug} me={me} initial={data} {navigate} onAccessRevoked={handleRevoked} onArticleDeleted={handleDeleted} />
{:else if phase === "gate"}
  <PinGate {slug} {navigate} onUnlocked={load} />
{:else if phase === "notfound"}
  <NotFoundPage {navigate} {slug} />
{:else if phase === "error"}
  <div class="page-shell">
    <div class="ambient" aria-hidden="true"></div>
    <BareHeader {navigate} />
    <main class="center-page">
      <section class="state-card">
        <p class="kicker">CONNECTION LOST</p>
        <h1 class="state-title">没能打开这张纸</h1>
        <p class="state-copy">{errorMessage}</p>
        <div class="state-actions">
          <button class="btn btn-ink btn-lg" type="button" onclick={load}>
            <RotateCw size={17} strokeWidth={2} /> 重试
          </button>
          <button class="btn btn-ghost btn-lg" type="button" onclick={() => navigate("/main")}>
            <ArrowLeft size={17} strokeWidth={2} /> 回到 /main
          </button>
        </div>
        <p class="card-version">Writer · {APP_VERSION_LABEL}</p>
      </section>
    </main>
  </div>
{:else}
  <LoadingScreen message={`正在打开 /${slug}…`} />
{/if}
