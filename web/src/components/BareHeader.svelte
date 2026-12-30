<script>
  import { Languages } from "lucide-svelte";
  import BrandMark from "./BrandMark.svelte";
  import ThemeToggle from "./ThemeToggle.svelte";
  import { t } from "../lib/i18n.svelte.js";
  import { currentLanguage, setLanguage } from "../lib/site.svelte.js";

  let { navigate, rightLabel = "", onRight = null } = $props();

  function toggleLanguage() {
    setLanguage(currentLanguage() === "en" ? "zh" : "en");
  }
</script>

<header class="bare-header">
  <a class="brand brand-link" href="/main" onclick={(event) => { event.preventDefault(); navigate("/main"); }}>
    <BrandMark />
  </a>
  <div class="bare-header-right">
    {#if rightLabel && onRight}
      <button class="btn btn-ghost btn-sm" type="button" onclick={onRight}>{rightLabel}</button>
    {/if}
    <button
      class="icon-btn bare-lang-btn"
      type="button"
      aria-label={t("切换界面语言")}
      title={t("切换界面语言")}
      onclick={toggleLanguage}
    >
      <Languages size={16} strokeWidth={2} />
    </button>
    <ThemeToggle />
  </div>
</header>
