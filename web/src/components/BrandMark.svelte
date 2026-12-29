<script>
  let { href = null, word = true, size = "md" } = $props();
</script>

{#if href}
  <a class="brand brand-link size-{size}" {href} aria-label="Writer 首页">
    <span class="brand-mark" aria-hidden="true"><span class="brand-glyph">w</span><span class="brand-dot"></span></span>
    {#if word}<span class="brand-word">Writer</span>{/if}
  </a>
{:else}
  <span class="brand size-{size}">
    <span class="brand-mark" aria-hidden="true"><span class="brand-glyph">w</span><span class="brand-dot"></span></span>
    {#if word}<span class="brand-word">Writer</span>{/if}
  </span>
{/if}
