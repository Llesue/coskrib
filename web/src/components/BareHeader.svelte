<script>
  import BrandMark from "./BrandMark.svelte";
  import ThemeToggle from "./ThemeToggle.svelte";

  let { navigate, rightLabel = "", onRight = null } = $props();
</script>

<header class="bare-header">
  <a class="brand brand-link" href="/main" onclick={(event) => { event.preventDefault(); navigate("/main"); }}>
    <BrandMark />
  </a>
  <div class="bare-header-right">
    {#if rightLabel && onRight}
      <button class="btn btn-ghost btn-sm" type="button" onclick={onRight}>{rightLabel}</button>
    {/if}
    <ThemeToggle />
  </div>
</header>
