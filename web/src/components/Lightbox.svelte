<script>
  import { Download, RotateCcw, X } from "lucide-svelte";
  import { Dialog } from "bits-ui";
  import { imageDownloadUrl, imageVariantUrl } from "../lib/format.js";
  import { t } from "../lib/i18n.svelte.js";

  let { image = null, onClose } = $props();
  const previewUrl = $derived(image ? imageVariantUrl(image.url, "preview") : "");
  const downloadUrl = $derived(image ? imageDownloadUrl(image.url) : "");
  const downloadName = $derived(image ? `image-${image.attachmentId || "download"}` : "image");

  const MIN_ZOOM = 0.5;
  const MAX_ZOOM = 5;

  let stageEl = $state(null);
  let imgEl = $state(null);
  let zoom = $state(1);
  let tx = $state(0);
  let ty = $state(0);
  let dragging = $state(false);

  let pointers = new Map();
  let dragStart = null;
  let pinchStart = null;
  let suppressClick = false;

  function clampValue(value, min, max) {
    return Math.min(max, Math.max(min, value));
  }

  function clampPan(nextTx = tx, nextTy = ty, nextZoom = zoom) {
    if (!stageEl || !imgEl) return { x: nextTx, y: nextTy };
    const stageW = stageEl.clientWidth;
    const stageH = stageEl.clientHeight;
    const baseW = imgEl.offsetWidth * nextZoom;
    const baseH = imgEl.offsetHeight * nextZoom;
    const limitX = Math.abs(baseW - stageW) / 2;
    const limitY = Math.abs(baseH - stageH) / 2;
    return {
      x: clampValue(nextTx, -limitX, limitX),
      y: clampValue(nextTy, -limitY, limitY),
    };
  }

  function resetZoom() {
    zoom = 1;
    tx = 0;
    ty = 0;
    dragging = false;
    dragStart = null;
    pinchStart = null;
  }

  function applyZoomAt(nextZoom, localX, localY) {
    const clamped = clampValue(nextZoom, MIN_ZOOM, MAX_ZOOM);
    if (Math.abs(clamped - zoom) < 0.0005) return;
    const ratio = clamped / zoom;
    const nextTx = localX - (localX - tx) * ratio;
    const nextTy = localY - (localY - ty) * ratio;
    zoom = clamped;
    const clampedPan = clampPan(nextTx, nextTy, clamped);
    tx = clampedPan.x;
    ty = clampedPan.y;
  }

  function stageCenter() {
    const rect = stageEl.getBoundingClientRect();
    return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2, width: rect.width, height: rect.height };
  }

  function handleWheel(event) {
    if (!image || !stageEl) return;
    event.preventDefault();
    const center = stageCenter();
    const localX = event.clientX - center.x;
    const localY = event.clientY - center.y;
    const factor = Math.exp(-event.deltaY * 0.0015);
    applyZoomAt(zoom * factor, localX, localY);
  }

  function pointerPair() {
    return Array.from(pointers.values()).slice(0, 2);
  }

  function midpointRelativeToStage(pts) {
    const center = stageCenter();
    return {
      x: (pts[0].x + pts[1].x) / 2 - center.x,
      y: (pts[0].y + pts[1].y) / 2 - center.y,
    };
  }

  function handlePointerDown(event) {
    if (!image || !stageEl) return;
    if (event.pointerType === "mouse" && event.button !== 0) return;
    pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    if (pointers.size === 1) {
      if (event.target === imgEl && zoom > 1) {
        dragging = true;
        dragStart = { x: event.clientX, y: event.clientY, tx, ty };
        try {
          stageEl.setPointerCapture(event.pointerId);
        } catch {
          // pointer capture is best effort
        }
        event.preventDefault();
      }
    } else if (pointers.size === 2) {
      dragging = false;
      dragStart = null;
      const pts = pointerPair();
      const dist = Math.hypot(pts[0].x - pts[1].x, pts[0].y - pts[1].y);
      pinchStart = {
        dist: Math.max(dist, 1),
        mid: midpointRelativeToStage(pts),
        zoom,
        tx,
        ty,
      };
      for (const id of pointers.keys()) {
        try {
          stageEl.setPointerCapture(id);
        } catch {
          // pointer capture is best effort
        }
      }
      event.preventDefault();
    }
  }

  function handlePointerMove(event) {
    if (!pointers.has(event.pointerId)) return;
    pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });

    if (pointers.size >= 2 && pinchStart) {
      const pts = pointerPair();
      const dist = Math.hypot(pts[0].x - pts[1].x, pts[0].y - pts[1].y);
      const mid = midpointRelativeToStage(pts);
      const nextZoom = clampValue(pinchStart.zoom * (dist / pinchStart.dist), MIN_ZOOM, MAX_ZOOM);
      const ratio = nextZoom / pinchStart.zoom;
      const nextTx = mid.x - (pinchStart.mid.x - pinchStart.tx) * ratio;
      const nextTy = mid.y - (pinchStart.mid.y - pinchStart.ty) * ratio;
      zoom = nextZoom;
      const clampedPan = clampPan(nextTx, nextTy, nextZoom);
      tx = clampedPan.x;
      ty = clampedPan.y;
      suppressClick = true;
      event.preventDefault();
    } else if (pointers.size === 1 && dragStart) {
      const dx = event.clientX - dragStart.x;
      const dy = event.clientY - dragStart.y;
      if (Math.abs(dx) + Math.abs(dy) > 0) suppressClick = true;
      const clampedPan = clampPan(dragStart.tx + dx, dragStart.ty + dy, zoom);
      tx = clampedPan.x;
      ty = clampedPan.y;
      event.preventDefault();
    }
  }

  function handlePointerEnd(event) {
    if (!pointers.has(event.pointerId)) return;
    pointers.delete(event.pointerId);
    try {
      stageEl?.releasePointerCapture(event.pointerId);
    } catch {
      // pointer capture may already be released
    }
    if (pointers.size < 2) pinchStart = null;
    if (pointers.size === 1 && zoom > 1) {
      const remaining = pointerPair()[0];
      dragStart = { x: remaining.x, y: remaining.y, tx, ty };
      dragging = true;
      suppressClick = true;
    } else {
      dragging = false;
      dragStart = null;
    }
  }

  function handleStageClick(event) {
    if (suppressClick) {
      suppressClick = false;
      return;
    }
    if (event.target === event.currentTarget) onClose?.();
  }

  $effect(() => {
    // Reset the view whenever a different image opens.
    const key = image ? `${image.attachmentId || ""}:${image.url || ""}` : "";
    if (!key) return;
    zoom = 1;
    tx = 0;
    ty = 0;
    dragging = false;
    pointers = new Map();
    dragStart = null;
    pinchStart = null;
    suppressClick = false;
  });

  $effect(() => {
    const stage = stageEl;
    if (!stage) return;
    stage.addEventListener("wheel", handleWheel, { passive: false });
    stage.addEventListener("pointerdown", handlePointerDown);
    stage.addEventListener("pointermove", handlePointerMove);
    stage.addEventListener("pointerup", handlePointerEnd);
    stage.addEventListener("pointercancel", handlePointerEnd);
    return () => {
      stage.removeEventListener("wheel", handleWheel);
      stage.removeEventListener("pointerdown", handlePointerDown);
      stage.removeEventListener("pointermove", handlePointerMove);
      stage.removeEventListener("pointerup", handlePointerEnd);
      stage.removeEventListener("pointercancel", handlePointerEnd);
    };
  });
</script>

<Dialog.Root open={!!image} onOpenChange={(open) => { if (!open) onClose?.(); }}>
  <Dialog.Portal>
    <Dialog.Overlay class="modal-overlay lightbox-overlay" />
    <Dialog.Content class="lightbox-content">
      {#if image}
        <Dialog.Title class="sr-only">{image.filename || t("图片预览")}</Dialog.Title>
        <div class="lightbox-top">
          <div class="lightbox-meta">
            <span class="lightbox-name">{image.filename || t("图片")}</span>
            {#if image.width && image.height}
              <span class="lightbox-dims">{image.width} × {image.height}</span>
            {/if}
            {#if Math.abs(zoom - 1) > 0.01}
              <span class="lightbox-zoom">{Math.round(zoom * 100)}%</span>
            {/if}
          </div>
          <div class="lightbox-actions">
            {#if Math.abs(zoom - 1) > 0.01 || Math.abs(tx) > 1 || Math.abs(ty) > 1}
              <button class="lightbox-btn" type="button" title={t("复位缩放")} onclick={resetZoom}>
                <RotateCcw size={15} strokeWidth={2} />
                <span class="lightbox-btn-label">{t("复位")}</span>
              </button>
            {/if}
            <a class="lightbox-btn" href={downloadUrl} download={downloadName} title={t("下载原图")}>
              <Download size={16} strokeWidth={2} />
              <span class="lightbox-btn-label">{t("下载原图")}</span>
            </a>
            <Dialog.Close class="lightbox-btn" aria-label={t("关闭大图")} title={t("关闭 (Esc)")}>
              <X size={18} strokeWidth={2.1} />
            </Dialog.Close>
          </div>
        </div>
        <div
          class="lightbox-stage"
          role="presentation"
          bind:this={stageEl}
          onclick={handleStageClick}
        >
          <img
            class={["lightbox-img", { dragging }]}
            bind:this={imgEl}
            src={previewUrl}
            alt={image.filename || t("图片")}
            draggable="false"
            ondblclick={(event) => {
              event.preventDefault();
              if (zoom === 1) {
                const center = stageCenter();
                applyZoomAt(2, event.clientX - center.x, event.clientY - center.y);
              } else {
                resetZoom();
              }
            }}
            style:transform={`translate3d(${tx}px, ${ty}px, 0) scale(${zoom})`}
          />
        </div>
      {/if}
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>
