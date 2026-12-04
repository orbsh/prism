# 0024 — 依赖只认 main；开发目录不是一种形状

> **Languages:** [English](0024-dependencies-follow-main.md)（主）· [中文](0024-dependencies-follow-main.zh-CN.md)

**状态**：Accepted（2026-12-04）

## 背景

这个仓的 manifest 用路径点名邻居：`aura-booth = { path = "../../../aura/crates/booth" }`，aura 的 engine、config、realm，gravity 的 booth，effector 的三个 crate，fluxen 的 `content`，krystallizer 的 `mem-server` 都一样。十条依赖，一个理由——写这段代码的机器上，这些仓就躺在旁边。

路径依赖描述的是**工作台**。带路径依赖的构建只能在那台正好把邻居 checkout 在那几个相对路径上的机器上成功，而且它静默读取工作树当时的模样——包括别人未提交的改动。没有 rev 可写，于是构建对着哪一版上游，没有地方记得住。

账单在 2026-12-04 到了。`cargo build -p prism` 报 `expected effector_protocol::Frame, found a different effector_protocol::Frame` 与 `expected aura_engine::Engine, found a different aura_engine::Engine`：prism 的路径依赖造出一份每个 crate 的拷贝，而 `gravity-booth`（它自己是经 git 拿到的）通过自己的 manifest 又拉了一份 aura，aura 再拉了一份 effector。同一个 crate 的两份拷贝，不是锁文件能修的版本偏差——那是**一张图的两条边写着两种方言**时的样子。

## 裁决

**RULING — 每条跨仓依赖都写仓库与分支：`{ git = "https://github.com/orbsh/<repo>", branch = "main" }`。不要路径依赖，manifest 里不钉 rev。工作树是改代码的地方，不是构建的地方。**

### 1. 整张图一种方言

`~/world` 每个仓的每份 manifest 里，依赖都是 `git`——aura、effector、gravity、krystallizer、mudra 已经这么做。这样解析器对每个 crate 只有一个身份：直接拿到的邻居，和经第三个仓拿到的同一个邻居，是同一个包、同一个类型、同一个 `Engine`。

### 1a. 被别人用 git 消费的仓，自己必须能被 git 消费

这条规则是可传递的，而且落实不是免费的：改这份 manifest 时揪出两个根本没法从 main 读的邻居。`gravity-booth@main` 用路径点名 `induction-guest`，于是 cargo 在 gravity 仓库里解析不到这个包（`no matching package named induction-guest found`）。gravity 对 induction 与 krystallizer 的依赖在同一次改动里改成了 git；krystallizer、fluxen、induction、schematic 本来就已经是。

这些都不能从消费方绕过：`[patch."https://github.com/orbsh/induction"]` 没用，因为 patch 替换的是"从某个 source 拿到的包"，而 path 依赖没有 source——它在 gravity 的 checkout 内部解析（`…/git/checkouts/gravity-*/crates/booth/../../../induction/…`），在那里就失败了。消费方唯一能做的，是把**整个中间 crate** 打回工作树，那是一次验证动作，不是修复。

这个家族里每个仓的共同教训：**一旦有人通过 git 消费你，你对邻居的路径依赖就不再是私事**——它变成一个只存在于作者那台机器上的依赖，而消费方的报错点着你的 crate 名字。

### 2. 上游什么时候动，就什么时候跟

`branch = "main"` 的含义是：锁文件记下今天的提交，`cargo update` 把它往前挪。升级没有第二套机制——上游落地，下一次 `cargo update` 就吃到；构建坏了，是与 main 的真实不兼容，而不是谁的工作树不干净。钉 rev 只留给「main 本身编不过」的时刻：一个带日期的临时动作，不是一种形状。

### 3. 验证未推送的邻居，用绝不入库的 patch

git 依赖唯一做不到的，是对着邻居的未提交改动构建。那种情况用

```toml
[patch."https://github.com/orbsh/aura"]
aura-engine = { path = "../aura/crates/engine" }
```

——只为这次验证而写，在结束它的那次提交之前删掉，永远不进已提交的 manifest。之所以把它写在这里，是因为上面那次失败正是**临时的方言变成了长期的那一种**。

### 4. 代价，说清楚

跨仓的改动，上游必须先推，下游才编得动——`push`，然后 `cargo update -p <crate>`，顺序如此。于是 CI 除了 `cargo build --locked` 什么都不需要：不用 checkout 邻居，不用准备步骤，不用去取一个 manifest 只是暗示过的仓。

## 后果

- **光靠 manifest，构建就可复现。** 新 clone 下来的 prism 有网就能编，`~/world` 里除了它自己什么都不需要。
- **邻居的本地改动在推送前不可见。** 这正是「仓库就是依赖」的读法：被依赖的是 main 说的东西，不是一个目录说的东西。
- **重复的 crate 从此是一个 manifest 错误**，不是一桩悬案：一个 URL、一个分支、一个包。
- **workspace 内部成员仍用 `path`。** `prism-protocol` 不是这个产品的依赖，它是产品的一部分。

## 相关记录

- effector ADR-0007、score ADR-0001 —— 这个仓的依赖所穿过的缝。
- `docs/PLAN.md` —— 里程碑与依赖形状在本仓索引里的位置。