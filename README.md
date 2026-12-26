# 阿萨拉牌盒 · 收集记录（asala-cardbox）

《三角洲行动》S10「裂变」赛季 **阿萨拉牌盒** 收集进度记录工具。

牌盒是红色工艺藏品，可收纳 **54 张不重复的阿萨拉扑克牌**（黑桃 / 红桃 / 梅花 / 方片各 13 张 + 大王 + 小王）。集齐后牌盒可带进局内和队友开牌局。这个工具用来点一点记录自己已经摸到哪些牌、还缺哪几张。

> 进度只统计 **54 张牌**；牌盒单独标记（已拥有 / 未拥有），不占进度。

![preview](docs/preview.png)

## 特性

- **54 张牌 + 牌盒全收录**：四种花色各 13 张 + 大王 / 小王，加 1 个牌盒单独标记
- **颜色跟着花色走**：红桃 / 方片为牌面红，黑桃 / 梅花为象牙白，小王金色、大王与牌盒红色；牌面左下角的小圆点表示稀有度（红：大王 / 牌盒；金：小王；紫：A；蓝：JQK；绿：2–10）
- **点一下即记录**：点击牌面切换已收集 / 未收集，乐观更新 + 请求串行排队，不会丢点击
- **进度只看 54 张牌**：总进度 x/54、每个花色 x/13，牌盒单独显示「已拥有 / 未拥有」
- **缺牌清单**：自动汇总未收集的牌，一键复制发给队友
- **整套集齐提示**：54 张牌齐了但没牌盒时，会提示牌盒的兑换 / 拾取方式；都有则出完成提示
- **进度存在 Cookie 里**：不登录、无数据库，刷新 / 重开浏览器进度都在
- **Rust 后端 + Svelte 前端**：后端单个二进制同时提供 API 和静态页面

## 技术栈

| 层 | 技术 |
| --- | --- |
| 后端 | Rust · axum 0.8 · tower-http · tokio |
| 前端 | Svelte 5（runes）· Vite 7 |
| 存储 | 浏览器 Cookie `asala_progress`（7 字节位图 + 时间戳，Base64URL 编码，Max-Age 1 年；其中 54 位是牌，1 位单独记牌盒） |

## 目录结构

```
asala-cardbox/
├── backend/
│   ├── Cargo.toml
│   ├── data/cards.json      # 55 张牌的唯一数据源（含稀有度）
│   └── src/main.rs          # axum 服务：API + Cookie 读写 + 静态文件托管
├── frontend/
│   ├── index.html
│   ├── vite.config.js       # 开发时 /api 代理到 :8080
│   └── src/
│       ├── App.svelte       # 整个页面与交互
│       ├── app.css          # 炭黑 / 象牙白 / 牌面红 配色样式
│       └── main.js
└── docs/preview.png
```

## 运行

需要 Rust（stable）和 Node.js 20+。

```bash
# 1. 构建前端（产物在 frontend/dist）
cd frontend
npm install
npm run build

# 2. 构建并启动后端（默认 http://localhost:8080，同时托管前端页面）
cd ../backend
cargo run --release
```

打开 <http://localhost:8080> 即可使用。

可选环境变量：

| 变量 | 默认 | 说明 |
| --- | --- | --- |
| `PORT` | `8080` | 监听端口 |
| `STATIC_DIR` | 自动查找 `frontend/dist` / `../frontend/dist` | 前端静态文件目录 |

前端开发模式（热更新，`/api` 自动代理到 8080）：

```bash
cd frontend && npm run dev   # http://localhost:5173
```

## API

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/cards` | 55 张牌的目录（id、花色、点数、名称、稀有度） |
| GET | `/api/state` | 读取当前 Cookie 中的收集进度，返回 `count` / `total`（只含 54 张牌）、`complete`、`boxOwned` 与完整 `collected` 列表 |
| POST | `/api/toggle` | `{ "id": "spade-A" }` 切换一张牌的收集状态，并通过 `Set-Cookie` 写回 |
| POST | `/api/set` | `{ "ids": ["spade-A", ...] }` 批量覆盖（导入用） |
| POST | `/api/reset` | 清空进度（Max-Age=0） |

牌 id 规则：`{suit}-{rank}`，如 `spade-A`、`heart-10`、`club-Q`、`diamond-2`；特殊牌 `joker-big`、`joker-small`、`box`（牌盒）。

`total` / `count` 只统计 54 张牌，牌盒是否拥有由 `boxOwned` 单独返回，不计入进度。

### Cookie 结构

```
asala_progress=v1.<base64url(8 字节位图)>.<unix 秒级时间戳>
```

位图的第 `i` 位对应 `backend/data/cards.json` 中第 `i` 张牌，所以 55 张牌只占 7 个有效字节，整个 Cookie 约 50 个字符，远低于 4KB 上限。Cookie 属性：`Path=/; Max-Age=31536000; SameSite=Lax`。

> 进度只存在你当前浏览器的 Cookie 里：换设备 / 清浏览器数据前，记得先点「复制清单」或截图备份。

## 数据说明

- 54 张扑克牌 + 牌盒的物品名、稀有度来自游戏内图鉴与玩家攻略：红色（大王、牌盒）> 金色（小王）> 紫色（A）> 蓝色（J/Q/K）> 绿色（2–10）。界面上颜色表示花色，稀有度以牌面左下角圆点表示。
- 牌盒获取：军需处·医疗部门可用「滑膛枪展品 + 本地特色首饰 + 燃料电池」兑换（仅仓库未拥有牌盒时可兑，30 级解锁），或局内保险箱 / 衣服口袋等容器拾取。游戏版本更新后以游戏内为准。

## 参考

- [阿萨拉牌盒有了吗？扑克牌收集攻略来了（微信公众号）](https://mp.weixin.qq.com/s?__biz=Mzk0ODc4NjExNA==&mid=2247498811&idx=1&sn=27be12f5232a2110b91f8b3463c12a79)
- [阿萨拉牌盒都可以合成了！大小王你在哪里？（微信公众号）](https://mp.weixin.qq.com/s?__biz=MzYzNTE2MDg1Ng==&mid=2247484917&idx=1&sn=e10754e42ac04ae1bdaf4aa4558c3806)
- [三角洲行动重磅更新！阿萨拉牌盒开放大红直兑（微信公众号）](https://mp.weixin.qq.com/s?__biz=MzY5NDI3NjQ1Nw==&mid=2247484036&idx=1&sn=cdb069a6674952856bde73ec29ace6b7)
- [三角洲：阿萨拉牌盒不用摸了，但是这价格有够离谱！（微信公众号）](https://mp.weixin.qq.com/s?__biz=MzYzOTg0ODU5Mw==&mid=2247484831&idx=1&sn=6e1785331e10cd2ab38bd89c87cdd085)
- [新大红新检视一览（17173 转载公众号）](https://news.17173.com/content/06302026/171139955.shtml)
