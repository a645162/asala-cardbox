# 运行时镜像只装一个静态二进制 —— 前后端都在构建阶段准备好。
# 镜像拉取小、启动快，也避免在服务器上编译 Rust。
ARG REG=docker.1ms.run

FROM ${REG}/library/alpine:3.20
RUN apk add --no-cache ca-certificates tzdata curl && \
    adduser -D -u 10001 app
WORKDIR /app

# 由构建脚本预先产出：
#   backend/target/x86_64-unknown-linux-musl/release/asala-cardbox  (静态 musl 二进制)
#   frontend/dist                                                  (Bun 构建的前端产物)
COPY backend/target/x86_64-unknown-linux-musl/release/asala-cardbox /usr/local/bin/asala-cardbox
COPY frontend/dist /app/dist

ENV PORT=8080 \
    STATIC_DIR=/app/dist \
    TZ=Asia/Shanghai
USER app
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=4s --start-period=5s \
    CMD curl -fsS http://127.0.0.1:8080/api/state || exit 1
CMD ["/usr/local/bin/asala-cardbox"]
