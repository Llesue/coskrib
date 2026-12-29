<script>
  import BrandMark from "./BrandMark.svelte";
  import { APP_VERSION_LABEL } from "../lib/version.js";

  let { message = "正在准备你的 Anon 名字…", error = "", onRetry = null } = $props();
</script>

<div class="center-screen">
  <div class={["loading-card", { "error-card": !!error }]}>
    <BrandMark size="lg" />
    {#if error}
      <p class="loading-title">出了点小状况</p>
      <p class="loading-text">{error}</p>
      {#if onRetry}
        <button class="btn btn-ink" type="button" onclick={onRetry}>重试</button>
      {/if}
    {:else}
      <div class="loading-dots" aria-hidden="true"><span></span><span></span><span></span></div>
      <p class="loading-text">{message}</p>
    {/if}
    <p class="card-version">Writer · {APP_VERSION_LABEL}</p>
  </div>
</div>
