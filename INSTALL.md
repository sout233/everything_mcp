# 安装提示词

用户会通过 README 里的提示词让 AI 读取这份文件。**下面是给 AI 的完整安装指令，请严格按顺序一步步来，千万别跳步。**

---

请帮我安装 everything-mcp 
（repo：github.com/sout233/everything_mcp）。

## 0. 先检查环境

1. 目前只支持 Windows（x64 / ARM64）。先查一下 `$env:PROCESSOR_ARCHITECTURE` 看系统架构：
   `AMD64` 对应 `x86_64-pc-windows-msvc`，`ARM64` 对应 `aarch64-pc-windows-msvc`，要是其他系统就直接停下来说明不支持。
2. 看看 Everything 有没有在运行：`Get-Process Everything`。
- 如果没启动，提醒用户打开它；如果压根没装 Everything，把 <https://www.voidtools.com/> 发给用户，等装好启动后再往下走。
  - 踩坑提示：要是 Everything 是用管理员身份运行的，你的 AI 终端也得开管理员权限才能连上（两边 IPC 权限必须一致）。要是后面遇到连接错误码 2，优先排查这个。

## 1. 问清楚保存目录（必做，不能跳过）

在下载任何东西之前，先问用户一句：“你想把 everything-mcp 放到哪个文件夹里？”
可以顺带建议默认放在 `%LOCALAPPDATA%\everything-mcp`，等用户点头确认了再动手，别自己擅自决定路径。

## 2. 下载安装包（直连不行就按顺序换路子）

目标下载地址（把 `{TARGET}` 换成第 0 步查出来的架构值）：

```text
[https://github.com/sout233/everything_mcp/releases/latest/download/everything-mcp-](https://github.com/sout233/everything_mcp/releases/latest/download/everything-mcp-){TARGET}.zip

```

按下面顺序挨个试，只要成功下下来（zip 文件非空且能正常解压）就ok：

1. 直接下载。
2. 走系统代理：先看 `HTTP_PROXY` / `HTTPS_PROXY` 环境变量，有就直接用（`curl.exe -x $env:HTTPS_PROXY`）。
没有配置环境变量的话，试试本地常见的代理端口 `http://127.0.0.1:7890` 和 `http://127.0.0.1:7897`。
3. 套 GitHub 加速镜像：在完整下载链接前面加前缀，比如
`https://gh-proxy.com/https://github.com/...` 或者 `https://ghfast.top/https://github.com/...`。
如果下回来的是 HTML 错误页，说明这个镜像挂了，换下一个前缀或者直接问用户有没有好使的镜像源。

## 3. 解压并跑一遍自检

1. 把 zip 解压到第 1 步用户确认好的目录里（里面会有 `everything-mcp.exe` 和 `README.md`）。
2. 运行 `<安装目录>\everything-mcp.exe --selftest`，正常情况下会输出类似这样的内容：
dll / version 1.4 / db loaded: Some(true) / indexed: <数字>，外加一条示例搜索结果。
3. 要是 selftest 报错了，根据提示排查原因：Everything 没开、权限没对齐，或者索引还没建完。
先把问题解决再往下走，千万别带着报错去改配置。

## 4. 写入 MCP 配置（自动识别当前客户端）

按顺序检测当前在用哪个工具，命中哪个就改哪个；要是全都没命中，就把下面四种手动配置方法都发给用户自己选。
改任何配置文件之前，先读取原内容，采用合并而不是直接覆盖，把人家原本配好的条目留好；拿不准的地方就问用户。

* **OpenCode**：`~/.config/opencode/opencode.json`
在 `"mcp"` 对象里加上：
`"everything": { "type": "local", "command": ["<exe 绝对路径>"], "enabled": true }`
* **Claude Code**：直接跑这行命令 `claude mcp add everything -- <exe 绝对路径>`
* **Claude Desktop**：`%APPDATA%\Claude\claude_desktop_config.json`
在 `"mcpServers"` 对象里加上：
`"everything": { "command": "<exe 绝对路径>", "args": [] }`
* **Codex CLI**：`~/.codex/config.toml`
加上这段：
```toml
[mcp_servers.everything]
command = "<exe 绝对路径>"

```



## 5. done

最后向用户汇报一下情况：装在哪个目录了、exe 的完整路径、实际改了哪个配置文件，以及 selftest 的输出结果。
