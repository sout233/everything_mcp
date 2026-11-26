# everything-mcp

给 AI 用的全局搜索 MCP 工具（利用 Everything）
Windows only，需要 [Everything](https://www.voidtools.com/) 在后台运行。

## 如何安装？

复制下面的提示词，然后发给 AI 即可：

```text
请帮我安装 everything-mcp 
（here：github.com/sout233/everything_mcp）。

第一步，读取完整安装说明：用 curl.exe 或 PowerShell 依次尝试以下 URL，拿到 markdown 全文就行：
1. https://cdn.jsdelivr.net/gh/sout233/everything_mcp@main/INSTALL.md
2. https://raw.githubusercontent.com/sout233/everything_mcp/main/INSTALL.md
   读不到时先试系统代理（HTTP_PROXY/HTTPS_PROXY 环境变量，或本地常见端口
   http://127.0.0.1:7890 / http://127.0.0.1:7897），再试在 URL 前加镜像前缀
   （如 https://gh-proxy.com/）。如果都失败了（比如 CDN 缓存还没生效），
   直接问我，我会把 INSTALL.md 的内容贴给你。

第二步，严格按 INSTALL.md 里的步骤执行。特别记住：下载任何东西之前，
必须先问我要把 everything-mcp 保存到哪个目录。

完成后提醒我重启 AI 客户端，然后就没有然后了
```

## 构建

```powershell
cargo build --release
```
