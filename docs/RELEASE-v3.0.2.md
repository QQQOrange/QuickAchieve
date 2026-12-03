# Quick Achieve v3.0.2

> 修复 v3.0.1 的方形背景回归。横条与网格页回到普通的**实色圆角底板**，
> 不再使用任何系统材质（亚克力 / 磨砂都没有）。

**SHA256: DF1C0FEF6A376998B5864E0D93161052A39ECC33415C278FE59CB9DB79E2CDE5**

## 修复

- **移除 DWM 薄亚克力**：v3.0.1 接上的 `SetWindowCompositionAttribute` +
  `ACCENT_ENABLE_ACRYLICBLURBEHIND` 按**窗口矩形**上材质，不认识 CSS 圆角，
  圆角外面被填成一块方框；横条与网格页共用同一个窗口，所以两处都有。
  现在整条链路（前端 `invoke`、Rust 命令、`win.rs` FFI，共约 180 行）已删除。
- **底色恢复实色**：`--qs-bg-fill` 的 alpha 回到 1，「横条不透明度」仍是唯一控制。
- 测试断言同步恢复为 alpha=1，并做过反向验证（改回 0.55 会失败）。

## 升级说明

- 从 v3.0.1 覆盖 exe 即可，配置格式未变。
- 升级后横条、网格页应恢复成"实色圆角 + 圆角外透明"，没有任何方形底板。

## 验证

- `cargo test -- --test-threads=1`：530 passed / 0 failed / 2 ignored
- `node tools/check-all.js`：UI 金丝雀 874/874、页面冒烟 56/56、命令表一致、
  英文残留 4（允许 5）、设置项一致 0，退出码 0
- 全仓 grep：`acrylic` / `set_bar_backdrop` / `syncBackdrop` / `ACCENT_ENABLE_ACRYLIC`
  零命中
- `cargo check` 告警数与改动前一致（7 条历史项，无新增）

## 已知问题

- 本轮为静态代码 + jsdom 断言验证，未做真机像素级截图；升级后建议人工看一眼
  明暗两套主题的横条与网格页四角。
