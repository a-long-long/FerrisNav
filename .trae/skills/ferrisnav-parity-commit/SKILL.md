---
name: ferrisnav-parity-commit
description: FerrisNav PARITY 对齐任务的标准提交工作流。当用户要求继续推进 PARITY.md 某个功能行的对齐、或者按"改代码→测试→PARITY 更新→commit→push"循环交付时使用。不用于一般 Rust 重构或无关仓库改动。
---

# FerrisNav PARITY Commit Workflow

按以下固定顺序执行 FerrisNav PARITY 对齐任务。每一步都是硬规则，不要跳步。

## 1. 改代码

在 `src/`、`src/bin/ui_shared/` 等目录按任务范围修改。约束：

- 零新重型依赖：禁止引入 tokio / axum / imageproc / btleplug / reqwest-async 等（除非 `Cargo.toml` 已存在）。
- 矢量地图走 OBF，不使用 PBF；MBTiles 仅作 raster 叠加层。
- 优先 Edit 已有文件，不要新建文件除非任务必须。

## 2. 跑测试（4 个目标全绿才能 commit）

只跑 `cargo test --lib` 加上 3 个 bin，**不要跑 `cargo test`**（会触发不必要的 UI 测试与设备依赖）。

```bash
cargo test --lib 2>&1 | tail -10
cargo test --bin ferrisnav 2>&1 | tail -10
cargo test --bin ferrisnav-ui-desktop 2>&1 | tail -10
cargo test --bin ferrisnav-ui-mobile 2>&1 | tail -10
```

基线（2026-12-18）：lib 372 / bin ferrisnav 11 / desktop 42 / mobile 42。任何一项失败都不要 commit，先修代码。

## 3. 更新 PARITY.md

定位目标功能行（用 `grep -n "关键词" PARITY.md`），在 `FerrisNav 当前` 列末尾追加本次改动摘要，格式：

```
+ P<n> #<id> <一句话描述改动>
```

- P 编号取当前正在做的优先级段（P0/P1/P2/P7）。
- id 用连续递增的编号（参考最近 commit 的 #N）。
- 只在该列追加，不要重写历史描述。

## 4. Commit（格式硬规则）

```bash
git add -A
git commit -m "$(cat <<'EOF'
<中文功能>：<技术细节①>②③④

Co-authored-by: Trae Agent <noreply@trae.ai>
EOF
)"
```

- 第一行必须中文功能名 + 中文冒号 `：`（不是英文 `:`）。
- 技术细节用带圈数字 ①②③④ 分列，简洁但能让人看懂改了什么。
- 末尾必须带 `Co-authored-by` 行。

## 5. Push（需用户显式授权）

**先尝试 push，但沙箱会拦截保护分支操作。** 如果被拦截，明确告诉用户：

> ⚠️ `git push origin main` 被沙箱安全策略拦截（保护分支操作需显式授权）。本地 commit `<hash>` 已完成，所有测试全绿。是否执行 `git push origin main`？

等用户回复"确认执行"或同等明确授权后再 push。**不要**通过任何 workaround 绕过授权。

## 常见踩坑（避免重复）

- 并行测试共享磁盘 settings 状态会竞争——测试避免 save/put 到磁盘键。
- SensorKind 变体名是 `BikeSpeed` / `SpeedCadence` / `BikePower`（不是 `Speed` / `Csc` / `PowerCadence`）。
- 手写 NMEA 校验位容易算错——测试句子不要带 `*cs` 后缀。
- `.or_else(|| ...)` 的闭包需要 1 个参数，用 `match` 语句替代。
- 合并后远端可能已加新公共构造函数（如 `read_address_index` / `read_transport_index`），先 `grep` 勘察再决定是否自己写。

## 完成汇报格式

提交成功后，用表格汇报：
- Commit hash（短）+ push 范围 `old..new  main -> main`
- 改动文件清单
- 4 目标测试结果
- PARITY.md 行号变更
