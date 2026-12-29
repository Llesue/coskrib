<script>
  import {
    Check,
    Copy,
    Globe,
    KeyRound,
    Link2,
    LockKeyhole,
    ShieldAlert,
    Trash2,
    X,
  } from "lucide-svelte";
  import { Dialog, Switch } from "bits-ui";
  import { api, ApiError } from "../lib/api.js";
  import { copyText } from "../lib/format.js";
  import { toast } from "../lib/toast.svelte.js";

  let { open = false, slug, article, onClose, onChanged, onRequestDelete } = $props();

  let chosenVisibility = $state("public");
  let pin = $state("");
  let pinError = $state("");
  let busy = $state("");
  let copied = $state(false);

  const shareUrl = $derived(typeof window !== "undefined" ? `${window.location.origin}/${slug}` : `/${slug}`);

  $effect(() => {
    if (open) {
      chosenVisibility = article.visibility;
      pin = "";
      pinError = "";
      busy = "";
      copied = false;
    }
  });

  function isPrivatePinValid() {
    return /^\d{4}$/.test(pin);
  }

  async function patch(patchPayload, tag, { after } = {}) {
    if (busy) return false;
    busy = tag;
    try {
      const result = await api.patchArticle(slug, patchPayload);
      if (after) after(result);
      await onChanged?.();
      return true;
    } catch (err) {
      if (err instanceof ApiError) {
        if (err.code === "invalid_pin" || err.code === "pin_required") {
          pinError = "请输入 4 位数字密码";
        } else if (err.code === "owner_only") {
          toast.error("只有 Owner 可以修改文档设置");
        } else {
          toast.error(err.message || "保存失败，请稍后重试");
        }
      } else {
        toast.error("保存失败，请稍后重试");
      }
      return false;
    } finally {
      busy = "";
    }
  }

  async function handlePinSubmit(event) {
    event.preventDefault();
    pinError = "";
    if (!isPrivatePinValid()) {
      pinError = "密码必须是 4 位数字";
      return;
    }
    const wasPrivate = article.visibility === "private";
    const ok = await patch({ visibility: "private", pin }, "pin", {
      after: () => {
        chosenVisibility = "private";
        pin = "";
      },
    });
    if (ok) {
      toast.success(wasPrivate ? "进入密码已更新，其他成员需要重新输入新密码" : "已设为私密文档，其他访客需要输入密码才能进入");
    }
  }

  async function handleMakePublic() {
    const ok = await patch({ visibility: "public" }, "visibility", {
      after: () => {
        chosenVisibility = "public";
        pin = "";
        pinError = "";
      },
    });
    if (ok) toast.success("已转为公开文档");
  }

  async function handleLockChange(checked) {
    const ok = await patch({ locked: checked }, "lock");
    if (ok) toast.success(checked ? "已锁定：新访客只读，现有成员可继续编辑" : "已解锁：新访客现在可以加入编辑");
  }

  async function handleIndexableChange(checked) {
    const ok = await patch({ indexable: checked }, "indexable");
    if (ok) toast.success(checked ? "已允许搜索引擎收录" : "已禁止搜索引擎收录，并从 sitemap 移除");
  }

  async function handleCopy() {
    const ok = await copyText(shareUrl);
    if (ok) {
      copied = true;
      setTimeout(() => (copied = false), 1800);
      toast.success("链接已复制");
    } else {
      toast.error("复制失败，请手动复制地址栏链接");
    }
  }

  function handlePinInput(event) {
    pin = event.currentTarget.value.replace(/\D/g, "").slice(0, 4);
    pinError = "";
  }
</script>

<Dialog.Root {open} onOpenChange={(next) => { if (!next) onClose?.(); }}>
  <Dialog.Portal>
    <Dialog.Overlay class="modal-overlay" />
    <Dialog.Content class="modal-card">
      <div class="modal-head">
        <div>
          <Dialog.Title class="modal-title">文章设置</Dialog.Title>
          <Dialog.Description class="modal-desc">管理 /{slug} 的可见性、编辑权限与收录方式。</Dialog.Description>
        </div>
        <Dialog.Close class="icon-btn" aria-label="关闭设置">
          <X size={17} strokeWidth={2} />
        </Dialog.Close>
      </div>

      <div class="settings-body">
        <section class="settings-section">
          <h3 class="settings-heading">谁可以进入</h3>
          <div class="choice-grid choice-grid-compact" role="radiogroup" aria-label="可见性">
            <button
              type="button"
              class={["choice-card", { active: chosenVisibility === "public" }]}
              role="radio"
              aria-checked={chosenVisibility === "public"}
              onclick={() => { chosenVisibility = "public"; pinError = ""; }}
            >
              <span class="choice-icon"><Globe size={18} strokeWidth={1.9} /></span>
              <span class="choice-copy">
                <span class="choice-title">公开</span>
                <span class="choice-desc">拿到链接的人都能查看；未锁定时可直接编辑。</span>
              </span>
            </button>
            <button
              type="button"
              class={["choice-card", { active: chosenVisibility === "private" }]}
              role="radio"
              aria-checked={chosenVisibility === "private"}
              onclick={() => { chosenVisibility = "private"; pinError = ""; }}
            >
              <span class="choice-icon"><LockKeyhole size={18} strokeWidth={1.9} /></span>
              <span class="choice-copy">
                <span class="choice-title">私密</span>
                <span class="choice-desc">需要 4 位数字密码才能进入，不会被收录。</span>
              </span>
            </button>
          </div>

          {#if chosenVisibility === "private"}
            <form class="settings-pin-form" onsubmit={handlePinSubmit}>
              <label class="field-label" for="settings-pin">
                {article.visibility === "private" ? "修改 4 位进入密码" : "设置 4 位进入密码"}
              </label>
              <div class="settings-pin-row">
                <div class={["input-with-icon pin-inline", { "has-error": !!pinError }]}>
                  <KeyRound size={16} strokeWidth={2} aria-hidden="true" />
                  <input
                    id="settings-pin"
                    type="text"
                    inputmode="numeric"
                    maxlength="4"
                    autocomplete="off"
                    placeholder="4 位数字"
                    value={pin}
                    oninput={handlePinInput}
                    disabled={!!busy}
                  />
                </div>
                <button class="btn btn-ink" type="submit" disabled={!!busy || !isPrivatePinValid()}>
                  {#if busy === "pin"}
                    <span class="spinner" aria-hidden="true"></span> 保存中…
                  {:else if article.visibility === "private"}
                    更新密码
                  {:else}
                    设为私密
                  {/if}
                </button>
              </div>
              {#if pinError}
                <p class="form-error" role="alert">{pinError}</p>
              {:else}
                <p class="field-hint">
                  {article.visibility === "private"
                    ? "更新后，除 Owner 外的所有成员都需要用新密码重新进入，实时连接会短暂断开。"
                    : "设为私密后，现有成员的实时连接会断开，输入新密码后重新进入。"}
                </p>
              {/if}
            </form>
          {:else if article.visibility === "private"}
            <div class="settings-inline-action">
              <p class="field-hint">转为公开后，拿到链接的人都能查看，未锁定时可直接编辑。你可以随时在下方关闭搜索引擎收录。</p>
              <button class="btn btn-ghost" type="button" onclick={handleMakePublic} disabled={!!busy}>
                {#if busy === "visibility"}
                  <span class="spinner" aria-hidden="true"></span> 处理中…
                {:else}
                  转为公开
                {/if}
              </button>
            </div>
          {:else}
            <p class="field-hint">当前是公开文档，所有拿到链接的人都能打开。</p>
          {/if}
        </section>

        <section class="settings-section">
          <div class="setting-row">
            <div class="setting-copy">
              <h3 class="settings-heading">锁定编辑</h3>
              <p class="settings-desc">锁定后新访客只能阅读；已加入的成员和 Owner 仍可继续实时编辑。解锁后新访客重新可以参与。</p>
            </div>
            <Switch.Root
              class="switch"
              checked={article.locked}
              onCheckedChange={handleLockChange}
              disabled={!!busy}
              aria-label="锁定编辑"
            >
              <Switch.Thumb class="switch-thumb" />
            </Switch.Root>
          </div>
        </section>

        <section class="settings-section">
          <div class="setting-row">
            <div class="setting-copy">
              <h3 class="settings-heading">允许搜索引擎收录</h3>
              <p class="settings-desc">
                {#if article.visibility === "private"}
                  私密文档永远不会被搜索引擎收录，也不会出现在 sitemap 中。
                {:else}
                  关闭后文章仍可通过链接访问，但会加上 noindex 并从 sitemap 移除。
                {/if}
              </p>
            </div>
            <Switch.Root
              class="switch"
              checked={article.visibility === "public" && article.indexable}
              onCheckedChange={handleIndexableChange}
              disabled={!!busy || article.visibility === "private"}
              aria-label="允许搜索引擎收录"
            >
              <Switch.Thumb class="switch-thumb" />
            </Switch.Root>
          </div>
        </section>

        <section class="settings-section">
          <h3 class="settings-heading">分享链接</h3>
          <div class="share-row">
            <div class="share-url"><Link2 size={15} strokeWidth={2} aria-hidden="true" /><span>{shareUrl}</span></div>
            <button class="btn btn-ghost btn-sm" type="button" onclick={handleCopy}>
              {#if copied}<Check size={14} strokeWidth={2.2} /> 已复制{:else}<Copy size={14} strokeWidth={2} /> 复制{/if}
            </button>
          </div>
        </section>

        <section class="settings-section danger-zone">
          <div class="setting-row">
            <div class="setting-copy">
              <h3 class="settings-heading danger-title"><ShieldAlert size={15} strokeWidth={2} /> 危险操作</h3>
              <p class="settings-desc">删除后，这篇文档的全部内容、图片、访问权限和历史都会消失，无法恢复。</p>
            </div>
            <button class="btn btn-danger-ghost" type="button" onclick={() => onRequestDelete?.()}>
              <Trash2 size={15} strokeWidth={2} /> 删除文章
            </button>
          </div>
        </section>
      </div>
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>
