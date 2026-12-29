<script>
  import { Download, X } from "lucide-svelte";
  import { Dialog } from "bits-ui";

  let { image = null, onClose } = $props();
</script>

<Dialog.Root open={!!image} onOpenChange={(open) => { if (!open) onClose?.(); }}>
  <Dialog.Portal>
    <Dialog.Overlay class="modal-overlay lightbox-overlay" />
    <Dialog.Content class="lightbox-content">
      {#if image}
        <Dialog.Title class="sr-only">{image.filename || "图片预览"}</Dialog.Title>
        <div class="lightbox-top">
          <div class="lightbox-meta">
            <span class="lightbox-name">{image.filename || "图片"}</span>
            {#if image.width && image.height}
              <span class="lightbox-dims">{image.width} × {image.height}</span>
            {/if}
          </div>
          <div class="lightbox-actions">
            <a class="lightbox-btn" href={`${image.url}?download=1`} download={image.filename || "image"} title="下载原图">
              <Download size={16} strokeWidth={2} />
              <span class="lightbox-btn-label">下载原图</span>
            </a>
            <Dialog.Close class="lightbox-btn" aria-label="关闭大图" title="关闭 (Esc)">
              <X size={18} strokeWidth={2.1} />
            </Dialog.Close>
          </div>
        </div>
        <div
          class="lightbox-stage"
          role="presentation"
          onclick={(event) => {
            if (event.target === event.currentTarget) onClose?.();
          }}
        >
          <img class="lightbox-img" src={image.url} alt={image.filename || "图片"} />
        </div>
      {/if}
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>
