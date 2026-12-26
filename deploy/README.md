# 部署说明

服务器位置：`~/Docker/Server/asala-cardbox/`

- `docker-compose.yml` → 容器监听容器内 8080，映射到宿主机 `127.0.0.1:8090`（只对本机 nginx 反代可见，不直接暴露公网）
- nginx 站点配置：`~/Docker/Nginx/nginx/conf.d/asala.conf`，反代 `http://127.0.0.1:8090`
- 域名：`https://asala.konghaomin.cn`（Cloudflare 橙云 + Origin 证书 `*.konghaomin.cn`）

常用命令：

```bash
cd ~/Docker/Server/asala-cardbox
docker compose up -d --build
docker compose logs -f
docker compose restart
```

前端构建产物直接打进镜像，静态资源由 Rust 后端一并托管，无需单独的 nginx 静态目录。
