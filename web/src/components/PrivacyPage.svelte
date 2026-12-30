<script>
  import { APP_VERSION_LABEL } from "../lib/version.js";
  import { t } from "../lib/i18n.svelte.js";
  import BareHeader from "./BareHeader.svelte";

  let { navigate } = $props();

  $effect(() => {
    document.title = t("隐私说明 · Coskrib");
  });
</script>

<div class="page-shell">
  <div class="ambient" aria-hidden="true"></div>
  <BareHeader {navigate} />

  <main class="seo-page privacy-page">
    <article class="seo-sheet">
      <p class="seo-kicker">{t("PRIVACY · 隐私说明")}</p>
      <h1 class="seo-title">{t("隐私说明")}</h1>
      <p class="seo-meta">{t("最后更新 · 2026-12-30")}</p>

      <div class="seo-content privacy-copy">
        <p>
          {t("Coskrib 是一个可自托管的实时共享文档工具。本文说明在正常使用本站时会产生哪些数据、这些数据如何被使用和保护，以及你可以怎么做。本站不接入第三方广告、统计或追踪脚本。")}
        </p>

        <h2>{t("我们处理哪些数据")}</h2>
        <ul class="privacy-list">
          <li><strong>{t("匿名身份")}</strong>{t("：")}{t("浏览器在本地计算一个不可逆的指纹哈希，服务端据此分配形如")} <code>AnonNNNN</code> {t("的昵称，并写入 HttpOnly 身份 Cookie。指纹只用于昵称分配，不作为权限凭据；你可以在协作中选择自定义昵称和头像，也可随时切回")} <code>AnonNNNN</code>{t("。")}</li>
          <li><strong>{t("文档与图片")}</strong>{t("：")}{t("你输入的文字、上传的图片以及文档修改历史存储在部署者控制的服务端数据库与数据目录中；公开文章的内容会被搜索引擎抓取。")}</li>
          <li><strong>{t("Cookie 与本地存储")}</strong>{t("：")}{t("用于身份（")}<code>wr_id</code>{t("）、Owner 身份、私密文章访问和主题偏好。所有敏感 Cookie 均为 HttpOnly；我们不会把登录凭据放入 localStorage。")}</li>
          <li><strong>{t("IP 地址与安全日志")}</strong>{t("：")}{t("为防止密码暴力尝试、滥用和故障排查，会记录必要的时间、IP 摘要、操作类型与失败次数；日志不记录 Cookie、密码、访问令牌或正文内容。")}</li>
          <li><strong>{t("图片元数据")}</strong>{t("：")}{t("上传与下载会清理 EXIF/GPS 等元数据，页面只使用随机附件标识，不暴露原始文件名。")}</li>
        </ul>

        <h2>{t("数据如何使用")}</h2>
        <ul class="privacy-list">
          <li>{t("提供多人实时编辑、权限校验、锁定、私密访问、图片展示与导出功能；")}</li>
          <li>{t("识别异常登录尝试并触发限流、提醒 Owner 升级密码；")}</li>
          <li>{t("为公开文章生成 SEO 首屏、sitemap 与分享卡片；私密文章不会被搜索引擎收录。")}</li>
        </ul>

        <h2>{t("公开与私密")}</h2>
        <p>
          {t("公开文章允许拿到链接的人查看和参与编辑（受锁定状态与 Owner 设置限制），并可能被搜索引擎收录；私密文章需要 PIN 或密码，默认")} <code>noindex, nofollow</code>{t("。Owner 可在文章设置中调整可见性与收录开关。")}
        </p>

        <h2>{t("数据存储与保留")}</h2>
        <p>
          {t("数据保存在部署者配置的服务器中，部署者负责主机安全、备份与保留期限。删除文章或附件后，对应数据会从数据库和上传目录中移除；备份副本按部署者的备份策略过期。图片防盗链与访问控制用于防止第三方将本站图片当作图床滥用。")}
        </p>

        <h2>{t("第三方共享")}</h2>
        <p>
          {t("本站不向第三方出售或共享个人数据，也不加载第三方统计、广告或远程字体。除法律法规要求或部署者维护安全所必需外，不会向外部披露数据。")}
        </p>

        <h2>{t("你的选择与联系")}</h2>
        <p>
          {t("你可以清除浏览器 Cookie 重置匿名身份、使用自定义昵称或切回匿名、让 Owner 移除成员，或删除自己上传的图片。关于本说明或数据处理的疑问，请联系本站部署者/管理员（由部署者在站点设置中提供联系方式）。")}
        </p>
      </div>

      <div class="privacy-foot">
        <a
          class="md-link"
          href="/main"
          onclick={(event) => {
            event.preventDefault();
            navigate("/main");
          }}>{t("回到 /main")}</a
        >
        <span class="privacy-dot" aria-hidden="true">·</span>
        <span class="app-version">{APP_VERSION_LABEL}</span>
      </div>
    </article>
  </main>
</div>
