<script>
  import BrandMark from "./BrandMark.svelte";
  import { APP_VERSION_LABEL } from "../lib/version.js";
  import { t } from "../lib/i18n.svelte.js";

  let { message = "", error = "", onRetry = null } = $props();
</script>

<div class="center-screen">
  <div class={["loading-card", { "error-card": !!error }]}>
    <BrandMark size="lg" />
    {#if error}
      <p class="loading-title">{t("出了点小状况")}</p>
      <p class="loading-text">{error}</p>
      {#if onRetry}
        <button class="btn btn-ink" type="button" onclick={onRetry}>{t("重试")}</button>
      {/if}
    {:else}
      <div class="loading-dots" aria-hidden="true"><span></span><span></span><span></span></div>
      <p class="loading-text">{message ? t(message) : t("正在准备你的 Anon 名字…")}</p>
    {/if}
    <p class="card-version">
      Coskrib · {APP_VERSION_LABEL} · <a class="version-link" href="/privacy">{t("隐私说明")}</a>
    </p>
  </div>
</div>
