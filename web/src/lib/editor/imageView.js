import { imageVariantUrl } from "../format.js";
import { t } from "../i18n-core.js";

/**
 * Inline image node view: renders the attachment as a small rounded thumbnail
 * inside the text flow; clicking opens the lightbox, while ProseMirror still
 * handles selection, deletion and drag/drop.
 */
export function createImageNodeView(openLightbox) {
  return (node) => {
    const dom = document.createElement("span");
    dom.className = "doc-image";
    dom.contentEditable = "false";

    const img = document.createElement("img");
    img.className = "doc-image-thumb";
    img.draggable = false;
    img.decoding = "async";
    img.loading = "lazy";
    img.alt = node.attrs.alt || "";
    img.src = imageVariantUrl(node.attrs.src, "thumb");
    dom.appendChild(img);

    const sync = (nextNode) => {
      dom.dataset.attachmentId = nextNode.attrs.attachmentId || "";
      dom.dataset.src = nextNode.attrs.src || "";
      dom.dataset.filename = nextNode.attrs.alt || "";
      img.src = imageVariantUrl(nextNode.attrs.src, "thumb");
      img.alt = nextNode.attrs.alt || "";
      dom.title = nextNode.attrs.alt
        ? t("{alt} · 点击查看大图", { alt: nextNode.attrs.alt })
        : t("点击查看大图");
    };
    sync(node);

    const handleClick = (event) => {
      event.preventDefault();
      event.stopPropagation();
      openLightbox({
        url: node.attrs.src,
        filename: node.attrs.alt || t("图片"),
        attachmentId: node.attrs.attachmentId || "",
        width: node.attrs.width || 0,
        height: node.attrs.height || 0,
      });
    };
    dom.addEventListener("click", handleClick);

    return {
      dom,
      update(nextNode) {
        if (nextNode.type.name !== "image") return false;
        node = nextNode;
        sync(node);
        return true;
      },
      selectNode() {
        dom.classList.add("is-selected");
      },
      deselectNode() {
        dom.classList.remove("is-selected");
      },
      stopEvent(event) {
        return event.type === "click";
      },
      ignoreMutation() {
        return true;
      },
      destroy() {
        dom.removeEventListener("click", handleClick);
      },
    };
  };
}
