<script>
  import { siteState } from "../lib/site.svelte.js";
  import { t } from "../lib/i18n.svelte.js";
  let { href = null, word = true, size = "md" } = $props();
</script>

{#if href}
  <a class="brand brand-link size-{size}" {href} aria-label={t("Coskrib 首页")}>
    <span class="brand-mark" aria-hidden="true"><span class="brand-glyph">Co</span><span class="brand-dot"></span></span>
    {#if word}<span class="brand-word">{siteState.name}</span>{/if}
  </a>
{:else}
  <span class="brand size-{size}">
    <span class="brand-mark" aria-hidden="true"><span class="brand-glyph">Co</span><span class="brand-dot"></span></span>
    {#if word}<span class="brand-word">{siteState.name}</span>{/if}
  </span>
{/if}
