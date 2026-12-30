<script>
  import { CircleAlert, CircleCheck, Info, X } from "lucide-svelte";
  import { dismissToast, toasts } from "../lib/toast.svelte.js";
  import { t } from "../lib/i18n.svelte.js";
</script>

<div class="toast-viewport" aria-live="polite" aria-atomic="false">
  {#each toasts as item (item.id)}
    <div class="toast toast-{item.kind}" role="status">
      <span class="toast-icon" aria-hidden="true">
        {#if item.kind === "success"}
          <CircleCheck size={17} strokeWidth={2.2} />
        {:else if item.kind === "error"}
          <CircleAlert size={17} strokeWidth={2.2} />
        {:else}
          <Info size={17} strokeWidth={2.2} />
        {/if}
      </span>
      <span class="toast-message">{item.message}</span>
      <button class="toast-close" type="button" aria-label={t("关闭提示")} onclick={() => dismissToast(item.id)}>
        <X size={15} />
      </button>
    </div>
  {/each}
</div>
