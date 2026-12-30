<script>
  import { ArrowLeft, FilePlus2 } from "lucide-svelte";
  import { APP_VERSION_LABEL } from "../lib/version.js";
  import { t } from "../lib/i18n.svelte.js";
  import BareHeader from "./BareHeader.svelte";

  let { navigate, slug = "", invalid = false } = $props();

  $effect(() => {
    document.title = t("页面不存在 · Coskrib");
  });
</script>

<div class="page-shell">
  <div class="ambient" aria-hidden="true"></div>
  <BareHeader {navigate} />

  <main class="center-page">
    <section class="state-card">
      <p class="kicker">404 · NOT FOUND</p>
      <h1 class="state-title">{invalid ? t("这个地址走不通") : t("这张纸还不存在")}</h1>
      {#if !invalid && slug}
        <p class="state-copy">
          <code class="inline-url">/{slug}</code> {t("还没有人创建。你可以现在开一张新纸，并成为它的 Owner。")}
        </p>
        <div class="state-actions">
          <button class="btn btn-ink btn-lg" type="button" onclick={() => navigate(`/new?slug=${encodeURIComponent(slug)}`)}>
            <FilePlus2 size={18} strokeWidth={2} /> {t("创建 /{slug}", { slug })}
          </button>
          <button class="btn btn-ghost btn-lg" type="button" onclick={() => navigate("/main")}>
            <ArrowLeft size={17} strokeWidth={2} /> {t("回到 /main")}
          </button>
        </div>
      {:else}
        <p class="state-copy">{t("这个地址不存在，可能被删除了，或者链接拼错了。")}</p>
        <div class="state-actions">
          <button class="btn btn-ink btn-lg" type="button" onclick={() => navigate("/main")}>
            <ArrowLeft size={17} strokeWidth={2} /> {t("回到 /main")}
          </button>
        </div>
      {/if}
      <p class="card-version">
        Coskrib · {APP_VERSION_LABEL} ·
        <a class="version-link" href="/privacy" onclick={(event) => { event.preventDefault(); navigate("/privacy"); }}>{t("隐私说明")}</a>
      </p>
    </section>
  </main>
</div>
