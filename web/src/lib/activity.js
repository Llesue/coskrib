import { t } from "./i18n.svelte.js";

const LABELS = {
  admin_login: "管理员登录",
  admin_login_failed: "管理员登录失败",
  article_created: "创建文章",
  article_claimed: "认领 Owner",
  article_deleted: "移入回收站",
  article_restored: "从回收站恢复",
  pin_failed: "密码尝试失败",
  pin_unlocked: "密码验证成功",
  pin_changed: "修改进入密码",
  settings_changed: "修改文章设置",
  member_removed: "移除成员",
  edit_requested: "申请编辑权限",
  edit_approved: "批准编辑申请",
  edit_rejected: "拒绝编辑申请",
  share_created: "创建分享链接",
  share_revoked: "撤销分享链接",
  share_opened: "打开分享链接",
  comment_added: "发表评论",
  comment_resolved: "处理评论",
  comment_deleted: "删除评论",
  snapshot_created: "保存快照",
  snapshot_restored: "恢复历史快照",
  snapshot_failed: "快照失败",
  recovery_code_generated: "生成恢复码",
  recovery_failed: "恢复码验证失败",
  owner_recovered: "通过恢复码恢复 Owner",
  pair_token_created: "生成配对码",
  device_paired: "新设备配对",
  device_revoked: "撤销设备",
  upload_added: "上传图片",
  upload_deleted: "删除图片",
  native_content_updated: "原生客户端更新内容",
  site_settings_changed: "修改全站设置",
};

export function activityLabel(event) {
  const label = LABELS[event];
  return label ? t(label, undefined, "log") : event;
}
