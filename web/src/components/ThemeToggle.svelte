<script>
  import { Moon, Sun } from "lucide-svelte";
  import { themeState, toggleTheme } from "../lib/theme.svelte.js";
  import { t } from "../lib/i18n.svelte.js";
</script>

<button
  type="button"
  class="icon-btn theme-toggle"
  onclick={toggleTheme}
  aria-label={themeState.value === "dark" ? t("切换到浅色模式") : t("切换到深色模式")}
  title={themeState.value === "dark" ? t("切换到浅色模式") : t("切换到深色模式")}
>
  {#if themeState.value === "dark"}
    <Sun size={17} strokeWidth={1.9} />
  {:else}
    <Moon size={17} strokeWidth={1.9} />
  {/if}
</button>
