<script>
  import { onMount } from "svelte";
  import { ArrowLeft, FilePlus2 } from "lucide-svelte";
  import { APP_VERSION_LABEL } from "../lib/version.js";
  import BareHeader from "./BareHeader.svelte";

  let { navigate, slug = "", invalid = false } = $props();

  onMount(() => {
    document.title = "页面不存在 · Writer";
  });
</script>

<div class="page-shell">
  <div class="ambient" aria-hidden="true"></div>
  <BareHeader {navigate} />

  <main class="center-page">
    <section class="state-card">
      <p class="kicker">404 · NOT FOUND</p>
      <h1 class="state-title">{invalid ? "这个地址走不通" : "这张纸还不存在"}</h1>
      {#if !invalid && slug}
        <p class="state-copy">
          <code class="inline-url">/{slug}</code> 还没有人创建。你可以现在开一张新纸，并成为它的 Owner。
        </p>
        <div class="state-actions">
          <button class="btn btn-ink btn-lg" type="button" onclick={() => navigate(`/new?slug=${encodeURIComponent(slug)}`)}>
            <FilePlus2 size={18} strokeWidth={2} /> 创建 /{slug}
          </button>
          <button class="btn btn-ghost btn-lg" type="button" onclick={() => navigate("/main")}>
            <ArrowLeft size={17} strokeWidth={2} /> 回到 /main
          </button>
        </div>
      {:else}
        <p class="state-copy">这个地址不存在，可能被删除了，或者链接拼错了。</p>
        <div class="state-actions">
          <button class="btn btn-ink btn-lg" type="button" onclick={() => navigate("/main")}>
            <ArrowLeft size={17} strokeWidth={2} /> 回到 /main
          </button>
        </div>
      {/if}
      <p class="card-version">Writer · {APP_VERSION_LABEL}</p>
    </section>
  </main>
</div>
