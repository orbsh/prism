# 连接与登录：从握手掌到 ctx 之外的 user

同样的四件事，prism 把它们放在**服务端**：连接一建立，venue 就把世界铺开；页面不需要先说自己是谁。本文给写部署的人与写 booth 的人各一半。

## 一、身份：握手那一刻就有了

prism 的页面是一份**bundle**（`crates/prism/src/assets.rs`：`/` 答 `<root>/index.html`），由渲染器（fluxen）挂载，连到 `/channel`。身份在 **HTTP upgrade** 就解析完了（`Gateway::identify`，`crates/prism/src/lib.rs:626`）：

- 活 token → 命名 `(device, user)` 并滑动过期；
- 没有可用 token → **当场铸一个新 device 和一个新 token**（所以客户端永远带着"下次能交回来的东西"离开）；
- 超出 idle 窗口 → 以匿名连接，但 device id 保留（别名活着、权限没了），并 `say(NOTICE_EVENT, {reason:"idle"})` 告诉页面。

这条链的前半段在渲染器：`mount(el, {token})` 或页面地址上的 `?token=` 由 `Boot::resolve` 取（`opts` 优先、地址兜底，fluxen `settings.rs:89`），拼成 `ws://{host}{path}?token=…&codec=…`（`ui_leptos/src/lib.rs:134`）。**渲染器到此为止**——`transport-ws` 里没有一行读写浏览器存储的代码，它不认识 `ui:token`，也不会替你把它带回来。

所以"刷新之后还是同一台设备"不是 prism 保证的：prism 只做两件事——地址上有 token 就认（`lib.rs:1046`），签发新 token 就作为事实写进 `ui:token` 槽（`ui.rs:1080`、`1129`）。**消费 `ui:token` 的是部署给的页面**（prism 仓库里没有任何 HTML/JS，页面来自 `deployment.root` 那个目录）。页面若存了它并在下次 `mount` 时传回，刷新才是同一个人；不存，每次刷新就是一台新 device。

闭环靠渲染器的槽钩子（fluxen ADR 0047）：页面 `hooks.slots["ui:token"]` 观察这个槽，订阅时补发当前值——这一点是必须的，因为 prism 在连接期就把它说了，那时页面还没 `mount` 完。已裁决要把这段前半移出渲染器（fluxen ADR-0046）：boot 不再读页面地址的 `?token=` / `?codec=`，
改由宿主在 `mount(el, {codec, token, query})` 里显式给；渲染器只拼接、不解释。届时这条链只剩
"宿主给它什么，它就用什么"，而 prism 的部署页面必须自己把 token 带回来。

## 二、连接：服务端先铺三层，才轮到 booth

`serve()`（`crates/prism/src/ui.rs:606`）在**读客户端第一个字节之前**依次说三层东西，顺序本身就是设计（注释原文："THE FRAME COMES FIRST"，ADR-0019）：

**第 1 层：外框（部署文件，不是代码）**

```rust
gw.ui_frames(device, ops_of(vec![shell.create()], "shell"));   // ui.rs:710
```

`Shell::create()`（`crates/prism/src/shell.rs:90`）只产出一条：

```json
{"action": "create", "slot": "", "data": <shell 文件的 root>}
```

`slot: ""` 是**整页根**——所以它只能由 venue 发，画它的不能是 booth。root 里有外框（header、导航、页容器、用户位），每个岛一个**空区**，区的 slot 名固定为 `island:<booth>`（`ISLAND = "island:"`）。这一步之后页面上有外框和若干空岛，谁也没画。

**第 2 层：这个观看者的事实（venue 自己算）**

```rust
gw.ui_frames(device, frame_data(&gw, device));                  // ui.rs:711
```

`frame_data()`（`ui.rs:285`）不是配置也不是 booth，是 venue 按这条连接算出来的：`set` 用户位（别名，未绑定就 `短id (guest)`）；对文件里声明的每个 region，`append` 一个导航项（id 是 booth 名，label 来自文件）+ 一个**页容器**，后者的 `slot.value.name` 是 `island:<booth>`，空着时显示一个 loading addon。

**第 3 层：连接事件，booth 才开始**

```rust
let island = gw.active_island(user0);
gw.connect_event(device, island).await;                        // ui.rs:713
```

venue 在平面上说 `ui:connect {device, island}`，**哪个 booth 声明了它，哪个 booth 拿帧回答**（通常是往自己的 `island:<booth>` 槽 `set` 一棵树）。没有声明它的 booth，就永远没人画那个岛——连接照样活着，不报错。

**为什么必须是这个顺序**（注释的原话）：区域的槽必须在任何 booth 被要求填之前就存在，因为 booth 的回答是一次 `set` 到那个槽；而 booth 自己画不了外框，因为它持有的是它看不见的其他 booth 的区域。所以：**文件 → 场所的事实 → booth 的画**，三件分开说，而不是一条大帧。

一个容易错过的细节：region 在文件里声明（`regions: [{booth, label}]`），但**没有任何东西从声明里渲染**——venue 遍历 root 树，找出 `slot.value.name` 以 `island:` 开头的槽才算数（`shell.rs:127`）。声明只提供列表和 label，槽才是真相。

## 三、登录：三条腿

| 谁 | 负责什么 |
|:--|:--|
| prism（venue） | 三个动词 `login`/`signup`/`logout`、device↔user 绑定、token、闲置时钟 |
| auth booth（可替换） | 凭据怎么证明（**call**：`op:"verify"` / `op:"register"`）、登录面长什么样（`ui:auth.screen`） |
| 应用/部署 | 声明哪些事件需要人（`@on` 的 `auth`），以及 shell 里那个 `auth` 区 |

**密码不走事件平面**：每个 emit 都会落一行 MQ，而没有路由消费的载荷会被未鉴权的 `/admin/dead` 服务出去；call 不写队列行。这是这层用 call 而不是 event 的全部理由。

流程（`ui.rs:835`）：

```
页面上行 {dest:"login", data:{...}}
  → gw.login_op(OP_VERIFY, device, &data)        // booth 的 verify call
  → Ok((user_id, fresh_token))
      → auth_set(user, user_id)                  // 这个连接的绑定
      → flush_missed(device, user_id)            // 欠下的帧先交
      → say(TOKEN_EVENT, …)                      // 轮换凭证，旧的当场作废
      → say(login, {device, user})               // 生命周期事件，应用绑它
  → Err(e) → say(NOTICE_EVENT, {detail})         // 失败不是异常
```

登出：撤销该 device 的全部 token，然后**发一个新的匿名 token**——页面手里不留死票。

## 四、门与登录面

判定只问**声明**（`requires_auth`，`lib.rs:1572`）：`ReceiveDecl.auth` 注册时变成 `Route.auth`，一次路由查询，不看 booth 内部。匿名连接发一个被 gate 的事件 → 拒绝发生在投递前，应用永远不知道有人试过，框架代它说两句：`ui:auth.required {event}`（auth booth 订阅，这是自动弹登录面的触发点）与一句给人的 `notice`。**auth 动词自己不被 gate**。

登录面是平台保留的唯一槽名 `auth`：shell 声明一个绑定到它的区，booth 往区里画（不能是根，`create` 会替换整页）。

## 五、booth 作者怎么写

```rust
// 一次 call 的两个操作；返回值就是答案，没有第二个回调
match op {
    OP_VERIFY   => /* 校验凭据 → Some(user_id) / None */,
    OP_REGISTER => /* 建账号并返回 user_id，或 None */,
}
// 登录面：订阅 ui:auth.request（SEEKING），画到 ui:auth.screen（ANSWER）
```

booth 只做两件事：给一个 `user id`，画一块面。prism 的 `identity.rs` 不移动——它只接过 booth 说出的那个 id。

## 六、用户的登录信息在哪

| 你要的 | 拿法 | 说明 |
|:--|:--|:--|
| 是谁（服务端） | 每次上行解析出的 `user`，随 envelope 发出 | `sender_json` 里带 `device`、`user`、`display_name` |
| 是谁（页面） | `ui:connect` / 事实里的 `device`、`socket.user` | 页面不自己判断身份，venue 每帧都答 |
| 账号资料 | booth 自己的表（`Account` ns 50、`Credential` ns 55） | 账号名只在 venue 的注册表里，booth 不复制 |
| 台账 | `identity::Registry`（okm） | token、device、user、活动时间 |

## 七、和 reflux 的对照：谁先说话

prism 的连接**带着身份出生、由服务端铺开**；reflux 的连接**默认匿名、由页面报出自己的世界**。prism 那一侧是一段顺序固定的服务端仪式（第一、二节），reflux 那一侧摊成客户端六件与服务端四步——步数相当，差别不在步数，在**发起者与信息的归属**。

**reflux 那一半**（`www/static/reflux.js`、`reflux/application.py`、`www/index.html`）：

- 客户端 runtime 的 `start(ui)` 收下 `mount()` 返回的那只上行句柄（fluxen ADR 0062 §5：一页可以多个区域，句柄属于实例，`window` 上没有全局了）；随后接 `popstate` → 上行 `reflux:nav`；给 `#main` 挂 `MutationObserver` → `mirror()`（读 `reflux:path` / `reflux:title` / `reflux:token` 三个 DOM 标记，写地址栏、标题、`localStorage`）；首屏跑一次 `mirror()` 与 `paint()`（把渲染器镜像到 `#main` 上的 `data-accent` / `data-round` 落成该子树的 `--*` 变量），再观察这几个属性。
- `reflux:hello` 不在 `start()` 里，挂在 `BOOT.hooks.open`：每一条新连接说一次 `{path, query?, token?}`，`path` 是换算过的应用路径。重连是另一次握手，服务端那时不认识旧 socket，所以每次都要重说。
- 服务端 `_on_hello` 四步：`location_of(frame)` 定 path 与 query；`_adopt` 把 token 换成 user（认不出就匿名，不报错——过期的凭证什么也没换来，不是错误）；`request_draw` 并 await，第一帧就是这一页；首次连接再 `announce("connect", …)`，交给应用自己的钩子。

**三条结构性原因。**

- **身份在哪一刻确定**：prism 的连接带着身份出生——token 走在 HTTP 握手里，服务端解析完才进 WS 处理器；连不认识的访问者也当场得到一个属于他自己的 device 和 token。reflux 的连接默认没有身份：token 只存在浏览器的 `localStorage`，而渲染器不把下行帧暴露给 runtime——runtime 看不见帧，只看得见 DOM 标记。于是"把凭证交上去"只有页面能做，服务端也只在登录之后才铸 token，并用标记发回；方向是反的：prism 从服务端往页面发，reflux 从页面往服务端报。
- **URL 归谁**：prism 的路由是 island，属于部署事实（`shell.islands()` 加上这个账号上次站的岛，`registry.last_island`），服务端自己挑；上次那个岛不在这个 frame 里时它会打一行日志说明为什么退回第一个。客户端不必说自己在哪，因为它没有"自己"。reflux 的路由属于应用与浏览器：深链、刷新、后退/前进都由地址栏发起，服务端在 hello 之前无从得知；`where()` 必须问浏览器，而 `reflux:path` 标记又把服务端的答案写回地址栏——同一条信息两个方向各写一次，换算收敛在 `toApp` / `toBrowser` 两个函数里。
- **渲染器暴露什么面**：prism 的渲染器在进程内（Rust），连接时可以 `say` 一帧、`ui_frames` 一组，想推什么推什么。reflux 的 runtime 在渲染器**外面**，只有两个口子：`send()` 上行、DOM 标记下行。客户端知道的每一件事因此都要走三手——标记、runtime 读、再上行或存储——`mirror()` / `adoptToken()` / `paint()` 是同一条边界的三次绕行。

**各自的代价。**

- prism 必须对一条还没说话的连接做出决定：发哪个岛、发什么凭证、要不要告诉它过期。为此要有 per-device 登记、积压帧队列、活动时钟——都是服务端长期持有的状态。
- reflux 的初始化曾是**两方协议**：页面 runtime 与 `_on_hello` 的时序必须对（句柄过去由渲染器第一次渲染时发布到 `window`，早于它启动就整页空白）。现在 `mount()` 同步返回句柄，`index.html` 拿到就交班——那个时序假设不再存在。
- 还有一处轻微重复：path 有两条写者（服务端标记、浏览器历史）。这不是疏忽，是两方协议的自然产物；把换算压进一个函数已经是在付账，而不是免账。

**能简化吗。**

- 把 reflux 的 hello 挪进握手（path 与 token 走 query）技术上可行：`index.html` 里 `location` 与 `localStorage` 都拿得到。但每次 `popstate` 要么重连、要么仍然需要第二条通道；而且 `<base>` 前缀换算会跑进 URL，变成服务端要解析的字符串。把"一帧上行"换成"一次重连"，不值。
- 把 prism 那套搬到 reflux，前提是服务端知道"这个设备现在在哪一页"——它不知道，除非客户端说。所以 hello 不是复杂度失控，是信息归属的必然结果。
- 真正还能省的是 reflux 侧的下行通道：`mirror()` 的三个标记是 runtime 唯一的下行。渲染器若肯让出一块面（页面挂载完成时的一次性回调，或者一个"这一帧画完了"的事件），就能少一个 `MutationObserver`，也能让"什么时候可以 `start()`"不再靠轮询。这是跨仓改动，值不值单说。

登录问答两边是同一个四边形：**声明决定谁要人 → 投递前拦 → 一个可替换的验证口子 → 凭证与服务端注册表**。reflux 侧的形状见 [reflux 的连接与登录](https://github.com/orbsh/reflux/blob/main/docs/connection-and-login.md)。
