# 阿萨拉牌盒 · 收集记录（asala-cardbox）

《三角洲行动》S10「裂变」赛季 **阿萨拉牌盒** 收集进度记录工具。

牌盒是红色工艺藏品，可收纳 **54 张不重复的阿萨拉扑克牌**（黑桃 / 红桃 / 梅花 / 方片各 13 张 + 大王 + 小王）。集齐后牌盒可带进局内和队友开牌局。这个工具用来点一点记录自己已经摸到哪些牌、还缺哪几张。

> 进度只统计 **54 张牌**；牌盒单独标记（已拥有 / 未拥有），不占进度。

## 特性

- **54 张牌 + 牌盒全收录**：按 **大王 / 小王 → 红桃 → 方片 → 黑桃 → 梅花 → 牌盒** 的顺序展示（四种花色各 13 张，加 1 个牌盒单独标记）
- **颜色跟着花色走**：红桃 / 方片为牌面红，黑桃 / 梅花为象牙白，小王金色、大王与牌盒红色；牌面左下角的小圆点表示稀有度（红：大王 / 牌盒；金：小王；紫：A；蓝：JQK；绿：2–10）
- **点一下即记录**：点击牌面切换已收集 / 未收集，乐观更新 + 请求串行排队，不会丢点击
- **进度只看 54 张牌**：总进度 x/54、每个花色 x/13，牌盒单独显示「已拥有 / 未拥有」
- **缺牌清单**：自动汇总未收集的牌，一键复制发给队友
- **JSON 导入 / 导出**：导出成带格式标识的 JSON 文件备份进度，支持「覆盖导入」和「合并导入」两种模式
- **整套集齐提示**：54 张牌齐了但没牌盒时，会提示牌盒的兑换 / 拾取方式；都有则出完成提示
- **登录 / 注册 + 云端存储**：PostgreSQL 存用户与牌数据，换设备登录同一账号自动同步
- **本地 + 云端双轨**：不登录也能用（进度存 Cookie）；登录后写云端。两边不一致时会弹提示让你选一份为准
- **管理员后台**：分「管理员 / 普通用户 / 全部」三个范围查询；可查看用户牌数据、清空 / 删除用户、重置密码、增减管理员权限
- **默认只列管理员**：后台打开时只查管理员，点「普通用户」标签才会去查普通用户
- **管理员账号可改**：`ADMIN_USERNAME` / `ADMIN_PASSWORD` 环境变量，Docker 部署时在 `.env` 里改
- **受保护管理员**：`ADMIN_USERNAME` 指定的账号始终是管理员，**不能取消管理员权限、不能删除**（其他管理员不受此限制，可以自由增删）
- **Rust 后端 + Svelte 前端**：后端单个二进制同时提供 API 和静态页面

## 功能截图

![preview](docs/preview.png)

## 技术栈

| 层 | 技术 |
| --- | --- |
| 后端 | Rust · axum 0.8 · tower-http · tokio |
| 前端 | Svelte 5（runes）· Vite 7 · Bun 作为包管理器 |
| 存储 | 本地：Cookie `asala_progress`（按牌 id 存，如 `v3.heart-A.spade-K.box.<时间戳>`，Max-Age 1 年）<br>云端：PostgreSQL（users / sessions / card_state 三张表） |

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

需要 Rust（stable）和 [Bun](https://bun.sh/)（本项目统一用 Bun，不用 npm）。

```bash
# 1. 构建前端（产物在 frontend/dist）
cd frontend
bun install
bun run build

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
cd frontend && bun run dev   # http://localhost:5173
```

## API

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/cards` | 55 张牌的目录（id、花色、点数、名称、稀有度） |
| GET | `/api/state` | 读取当前 Cookie 中的收集进度，返回 `count` / `total`（只含 54 张牌）、`complete`、`boxOwned` 与完整 `collected` 列表 |
| POST | `/api/toggle` | `{ "id": "spade-A" }` 切换一张牌的收集状态，并通过 `Set-Cookie` 写回 |
| POST | `/api/set` | `{ "ids": ["spade-A", ...] }` 批量覆盖（导入用） |
| POST | `/api/reset` | 清空进度（Max-Age=0），已登录时同时清空云端 |
| POST | `/api/set` | 批量设置牌集合 `{ ids: [...] }`，导入用 |
| POST | `/api/auth/register` | 注册并自动登录 `{ username, password }` |
| POST | `/api/auth/login` | 登录 `{ username, password }` |
| POST | `/api/auth/logout` | 注销当前会话 |
| GET | `/api/auth/me` | 当前登录用户与管理员标记 |
| POST | `/api/auth/password` | 修改密码 `{ oldPassword, newPassword }`，其他设备会话失效 |
| POST | `/api/sync/to-cloud` | 用本地进度覆盖云端 |
| POST | `/api/sync/from-cloud` | 用云端进度覆盖本地 |
| GET | `/api/admin/users` | 管理员：用户列表。`?scope=admins`（默认，只返回管理员）/ `users`（只返回普通用户）/ `all`（全部） |
| GET | `/api/admin/stats` | 管理员：站点统计 |
| GET | `/api/admin/users/{id}/cards` | 管理员：查看某用户的牌数据 |
| POST | `/api/admin/users/{id}/reset` | 管理员：清空某用户进度 |
| POST | `/api/admin/users/{id}/delete` | 管理员：删除某用户 |
| POST | `/api/admin/users/{id}/password` | 管理员：重置某用户密码 `{ password }` |
| POST | `/api/admin/users/{id}/admin` | 管理员：设置管理员权限 `{ isAdmin }` |

牌 id 规则：`{suit}-{rank}`，如 `spade-A`、`heart-10`、`club-Q`、`diamond-2`；特殊牌 `joker-big`、`joker-small`、`box`（牌盒）。

`total` / `count` 只统计 54 张牌，牌盒是否拥有由 `boxOwned` 单独返回，不计入进度。

### Cookie 结构

```
asala_progress=v3.<牌 id 用点号连接>.<unix 秒级时间戳>
例：asala_progress=v3.heart-A.spade-K.box.1798300000
```

按 **牌 id（key）** 存，不依赖卡牌顺序——调整展示顺序 / 增删顺序都不会影响已记录的进度。整套 54 张牌 + 牌盒也只占约 600 字符，远低于 4KB。

> 兼容性：旧版 v1 / v2 用的是位图（位序绑定当时的 cards.json 顺序），后端仍能只读解码并映射到当前顺序，写入统一为 v3。上线迁移完成后可以删掉这段兼容代码。

Cookie 属性：`Path=/; Max-Age=31536000; SameSite=Lax`。

> 进度只存在你当前浏览器的 Cookie 里：换设备 / 清浏览器数据前，记得先点「复制清单」或截图备份。

## 部署

> 作者的在线版本已下线（域名 `asala.konghaomin.cn` 不再解析）。项目本身保留，下面是自部署方式。

### Docker Compose（推荐）

`deploy/` 下是一套完整的自部署编排：PostgreSQL 16 + 应用容器。

```bash
# 1. 构建产物（前端 Bun 构建，后端 musl 静态二进制）
./deploy/build.sh

# 2. 准备环境变量（复制后填自己的密码，.env 已在 .gitignore 中）
cp deploy/.env.example deploy/.env
# POSTGRES_PASSWORD=...
# ADMIN_USERNAME=admin
# ADMIN_PASSWORD=...

# 3. 启动
docker compose up -d --build      # 使用根目录下的 docker-compose.yml
docker compose logs -f
```

容器：`asala-postgres`（数据存 named volume `postgres-data`）+ `asala-cardbox`（映射 `127.0.0.1:8090`）。

`ADMIN_USERNAME` / `ADMIN_PASSWORD` 只在账号**不存在**时创建；已存在则不会覆盖你改过的密码（想重置就进后台管理里改）。

`ADMIN_USERNAME` 指定的账号是**受保护管理员**：在后台里无法取消它的管理员权限，也无法删除它。其他管理员账号可以自由设为管理员或取消、删除。

镜像很轻：运行时只有 Alpine + 一个 2.9MB 的静态二进制 + 前端产物。Dockerfile 里预留了镜像站前缀 `ARG REG=docker.1ms.run`，拉不动时改这一行。

### 不用 Docker，直接跑

```bash
# 起一个 PostgreSQL
docker run -d --name asala-pg -e POSTGRES_USER=asala -e POSTGRES_PASSWORD=xxx -e POSTGRES_DB=asala -p 5432:5432 postgres:16-alpine

# 前端构建（Bun）
cd frontend && bun install && bun run build && cd ..

# 后端（Rust）
DATABASE_URL=postgres://asala:xxx@127.0.0.1:5432/asala \
ADMIN_USERNAME=admin ADMIN_PASSWORD=admin \
cargo run --release --manifest-path backend/Cargo.toml
```

不设 `DATABASE_URL` 时应用会以「纯本地模式」启动：登录相关接口返回 503，其余功能（Cookie 存储）照常可用。

### 反向代理（可选）

用 nginx 反代 `http://127.0.0.1:8090` 即可，`deploy/` 里没有附带 nginx 配置（按自己的证书/域名环境写）。Cloudflare 橙云 + Origin 证书、Let's Encrypt 等都适用。

## JSON 导入 / 导出

导出得到一个 JSON 文件：

```json
{
  "format": "asala-cardbox/v1",
  "exportedAt": "2026-12-27T01:24:33.433Z",
  "user": "admin",
  "total": 55,
  "cardsTotal": 54,
  "collected": ["spade-A", "heart-7", "diamond-K"],
  "boxOwned": false,
  "collectedWithBox": ["spade-A", "heart-7", "diamond-K"]
}
```

导入时字段很宽容，以下写法都能识别：

```json
{ "collected": ["spade-A", "heart-10"], "boxOwned": true }
{ "collectedWithBox": ["spade-A", "box"] }
{ "cards": ["spade-A"] }
["spade-A", "heart-10"]
```

- **覆盖导入**：用文件里的牌完全替换当前进度
- **合并导入**：把文件里的牌加入当前进度，已有牌保留

牌 id 规则见下文；无效的 id 会被自动忽略。

## 数据说明

- 54 张扑克牌 + 牌盒的物品名、稀有度来自游戏内图鉴与玩家攻略：红色（大王、牌盒）> 金色（小王）> 紫色（A）> 蓝色（J/Q/K）> 绿色（2–10）。界面上颜色表示花色，稀有度以牌面左下角圆点表示。
- 牌盒获取：军需处·医疗部门可用「滑膛枪展品 + 本地特色首饰 + 燃料电池」兑换（仅仓库未拥有牌盒时可兑，30 级解锁），或局内保险箱 / 衣服口袋等容器拾取。游戏版本更新后以游戏内为准。

## 参考

- [阿萨拉牌盒有了吗？扑克牌收集攻略来了（微信公众号）](https://mp.weixin.qq.com/s?__biz=Mzk0ODc4NjExNA==&mid=2247498811&idx=1&sn=27be12f5232a2110b91f8b3463c12a79)
- [阿萨拉牌盒都可以合成了！大小王你在哪里？（微信公众号）](https://mp.weixin.qq.com/s?__biz=MzYzNTE2MDg1Ng==&mid=2247484917&idx=1&sn=e10754e42ac04ae1bdaf4aa4558c3806)
- [三角洲行动重磅更新！阿萨拉牌盒开放大红直兑（微信公众号）](https://mp.weixin.qq.com/s?__biz=MzY5NDI3NjQ1Nw==&mid=2247484036&idx=1&sn=cdb069a6674952856bde73ec29ace6b7)
- [三角洲：阿萨拉牌盒不用摸了，但是这价格有够离谱！（微信公众号）](https://mp.weixin.qq.com/s?__biz=MzYzOTg0ODU5Mw==&mid=2247484831&idx=1&sn=6e1785331e10cd2ab38bd89c87cdd085)
- [新大红新检视一览（17173 转载公众号）](https://news.17173.com/content/06302026/171139955.shtml)
