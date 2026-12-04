# 0023 —— renderer 是一个普通摊位

> **Languages:** [English](0023-the-renderer-is-an-ordinary-booth.md)（主） · [中文](0023-the-renderer-is-an-ordinary-booth.zh-CN.md)

**Status:** Accepted（2026-12-04）。为 aura ADR-0057 记录的案例；依赖 aura ADR-0012（路由）与 prism ADR-0018（设备与用户）。

## 背景

页面画出的每一帧都以事件的形式到达。总得有人把这些事件从 realm 上取下来放到 socket 上，而 venue 是唯一知道哪个 socket 属于谁的进程。

venue 本可以是引擎里的一个特例——一个 hook、一个传输适配器、一个宿主在启动时接上的回调。它不是其中任何一个：`renderer` 是一个和别的摊位一样注册进来的摊位，一条 `ReceiveDecl` 加一个 Rust 体。这条记录说的是这个案例在真实代码里长什么样、换来了什么，因为 aura ADR-0057 正是拿它做论证。

## 声明

```rust
receives: vec![aura_booth::ReceiveDecl {
    // 带星号：aura 靠 `event.ends_with('*')` 认出通配，不带星的声明会绑一条
    // 名为 `ui:` 的确切队列，而没有任何东西往那里发布——路由命中，投递静默不发生。
    event: format!("{UI_PREFIX}*"),          // "ui:*"
    entry: None,
    resolution: aura_booth::RouteResolution::Singleton,
    wildcard: true,
    // venue 的扇出是公开的：它施加的门在它投递的事件上，从不在"投递这个动作"上。
    auth: false,
}],
concurrency: aura_booth::Concurrency::Queued,
```

`Singleton` 因为 venue 是一个进程而不是每个客户端一个；一个视图事件需要指定渲染端时在 payload 里写 `device`，扇出在处理器内部完成。`Queued` 因为一个要往许多 socket 发送的处理器不该被下一帧重入。

## 体里持有什么

在线连接表，别的什么都没有：

```rust
type UiConns = Arc<Mutex<HashMap<u64, UiConn>>>;

struct UiConn {
    tx: mpsc::UnboundedSender<Vec<Content<Value>>>,  // 一条消息 = 一组操作
    device: identity::DeviceId,
    user: AuthField,                                // 每次上行都由服务端解析
}
```

表里没有 socket。每条连接的写任务拥有自己那一半线路，从 `tx` 的接收端取消息；摊位只能查连接、入队。这就是为什么慢页面阻塞不了摊位，以及为什么这个选择的代价是无界排队而不是背压：`let _ = c.tx.send(ops.clone())` 在接收端已经消失时就丢掉，表项的生命周期属于连接任务，从不属于发送方。

## 处理器做什么

1. **从信封里读路由。** Rust 体不会被告诉具体是哪个事件触发（具体名字被分派器消费掉了），所以发方在 `name` 里声明收件事件，并带着同样的 `ui:` 前缀；venue 剥掉标记后转发 payload——页面不是这套词汇的一方。
2. **解析收件面。** `device` 是一条连接，`user` 是一个账户名下所有在线设备，两个都不写是所有人（ADR-0018 §3：摊位不能枚举设备）。两种情况下都排除发送者：页面不该听见自己输入的回声。
3. **判断载荷的种类。** 操作列表是要画的；其它都是数据，随一个 `set` 进入以事件名命名的 slot。两种形状在这条线上都合法，渲染端决定它能拿它们做什么。
4. **给 slot 加命名空间。** 声明了 `island` 的帧，其 slot 名字会加上该前缀，于是要写进另一个界面就得知道它在页面上的名字——一个摊位不会被告诉的事实。区域来自信封，不来自事件名的拼写：事件说的是发生了什么（`ui:layout`），只有一部分名字带摊位段。
5. **每条连接发一条列表**，并如实处理空的情况：账户名下没有醒着的屏幕时，帧被留住（`defer`），等它某个设备证明身份时交付；设备地址没有可留存它的主人，所以那只记一条日志。

程序客户端走同一条事件的另一条腿：数据形状同时以 `{ev, args}` 送到事件寻址的对等连接——同一个事件，不含绘制。

## 后果

- **一条前缀路由，不是一张名字表。** venue 订阅 `ui:`，而不是订阅一张得和每个发方保持同步的名单。一个还没人写过的名字照样能到达页面。
- **`ui:` 是标记，不是绕道。** 事件和其它事件一样由 realm 路由；前缀的作用是让 venue 在决定什么能上线时，分得清页面自己的词汇与内部事件。
- **引擎永远不会知道页面是什么。** aura 里没有 socket、设备、绘制的概念；venue 是一个带着表的订阅者，而那张表换成任何别的部署的表也一样。
- **门在事件上，不在动作上。** `auth: false` 是刻意的两步：venue 接受每一条 `ui:` 事件，在投递时施加身份约束，因为一个事件能到达，本身已是 realm 的事。

## 测试

```
cargo test -p prism --test ui_leg
cargo test -p prism --test peer_leg
```

## 相关记录

- aura ADR-0057 —— 为什么接收是摊位声明，永远不是裸回调。
- aura ADR-0012 —— 路由与死信环。
- prism ADR-0018 —— 设备、用户，以及摊位算不出的收件面。
- prism ADR-0019 —— 页面外框是一个文件，区域是一个地址。
- gravity ADR-0020 —— 另一个案例：一个轮次的订阅。