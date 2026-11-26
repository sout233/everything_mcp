//! mcp tool surface, everything the AI can call

use rmcp::{
    handler::server::{
        router::tool::ToolRouter,
        wrapper::{Json, Parameters},
    },
    model::{Implementation, ServerCapabilities, ServerConfig},
    schemars, tool, tool_handler, tool_router, ServerHandler,
};
use serde::{Deserialize, Serialize};

use crate::everything::{self, sort, QueryOptions};

const INSTRUCTIONS: &str = "\
本服务器通过正在运行的 Everything 客户端做全盘文件名/路径搜索（NTFS USN 索引，毫秒级）。

工具：
- search_files：搜索并返回文件/文件夹条目（名称、父目录、完整路径、大小、修改时间）。
- count_files：只统计命中数量，不返回条目，适合先确认结果规模。
- everything_status：检查 Everything 连接、索引条目数与 DLL 路径。

query 使用 Everything 搜索语法（大小写不敏感的子串匹配）：
- 空格分隔多个条件 = AND，例如 `foo bar`（文件名同时包含 foo 和 bar）
- `|` = OR，`!` = NOT，`\"短语\"` = 精确短语
- 通配符 `*` `?`；`ext:rs;toml`、`file:`、`folder:`、`path:E:\\proj`、`size:>10mb`、`dm:today` 等搜索函数
- regex=true 时整个 query 按正则解释（此时搜索函数不可用）
- 只想在某个目录下找：在 query 里追加 `path:D:\\some\\dir`

限制：max_results 默认 100，最大 1000；用 offset 翻页。返回的 full_path 可直接交给文件读写工具使用。";

#[derive(Debug, Clone, Copy, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SortOrder {
    /// name ascending, the Everything default
    NameAsc,
    NameDesc,
    PathAsc,
    PathDesc,
    SizeAsc,
    /// largest first, good for finding what eats disk space
    SizeDesc,
    ExtensionAsc,
    ExtensionDesc,
    DateCreatedAsc,
    DateCreatedDesc,
    DateModifiedAsc,
    /// most recently modified first
    DateModifiedDesc,
}

impl SortOrder {
    fn code(self) -> u32 {
        match self {
            SortOrder::NameAsc => sort::NAME_ASCENDING,
            SortOrder::NameDesc => sort::NAME_DESCENDING,
            SortOrder::PathAsc => sort::PATH_ASCENDING,
            SortOrder::PathDesc => sort::PATH_DESCENDING,
            SortOrder::SizeAsc => sort::SIZE_ASCENDING,
            SortOrder::SizeDesc => sort::SIZE_DESCENDING,
            SortOrder::ExtensionAsc => sort::EXTENSION_ASCENDING,
            SortOrder::ExtensionDesc => sort::EXTENSION_DESCENDING,
            SortOrder::DateCreatedAsc => sort::DATE_CREATED_ASCENDING,
            SortOrder::DateCreatedDesc => sort::DATE_CREATED_DESCENDING,
            SortOrder::DateModifiedAsc => sort::DATE_MODIFIED_ASCENDING,
            SortOrder::DateModifiedDesc => sort::DATE_MODIFIED_DESCENDING,
        }
    }
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SearchParams {
    /// Everything query string, e.g. `*.rs path:E:\\sout_engine`, `ext:ps1 dm:today`, `report !draft`
    pub query: String,
    /// how many results to return, default 100, range 1..=1000
    #[serde(default)]
    pub max_results: Option<u32>,
    /// skip the first N matches for paging, default 0
    #[serde(default)]
    pub offset: Option<u32>,
    /// sort order, name ascending by default
    #[serde(default)]
    pub sort: Option<SortOrder>,
    /// when true the whole query matches the full path instead of just the file name
    #[serde(default)]
    pub match_path: Option<bool>,
    /// match case, default false
    #[serde(default)]
    pub match_case: Option<bool>,
    /// match whole words only, default false
    #[serde(default)]
    pub match_whole_word: Option<bool>,
    /// when true the query is treated as a regular expression
    #[serde(default)]
    pub regex: Option<bool>,
}

impl SearchParams {
    fn into_options(self) -> QueryOptions {
        let max_results = self.max_results.unwrap_or(100).clamp(1, 1000);

        QueryOptions {
            query: self.query,
            max_results,
            offset: self.offset.unwrap_or(0),
            sort: self
                .sort
                .map(SortOrder::code)
                .or(Some(sort::NAME_ASCENDING)),
            match_path: self.match_path.unwrap_or(false),
            match_case: self.match_case.unwrap_or(false),
            match_whole_word: self.match_whole_word.unwrap_or(false),
            regex: self.regex.unwrap_or(false),
        }
    }
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CountParams {
    /// Everything query string, same syntax as search_files
    pub query: String,
    #[serde(default)]
    pub match_path: Option<bool>,
    #[serde(default)]
    pub match_case: Option<bool>,
    #[serde(default)]
    pub match_whole_word: Option<bool>,
    #[serde(default)]
    pub regex: Option<bool>,
}

impl CountParams {
    fn into_options(self) -> QueryOptions {
        QueryOptions {
            query: self.query,
            max_results: 0,
            offset: 0,
            sort: None,
            match_path: self.match_path.unwrap_or(false),
            match_case: self.match_case.unwrap_or(false),
            match_whole_word: self.match_whole_word.unwrap_or(false),
            regex: self.regex.unwrap_or(false),
        }
    }
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct FileEntry {
    /// file name without the directory
    pub name: String,
    /// parent directory
    pub path: String,
    /// full path
    pub full_path: String,
    /// true for directories
    pub is_dir: bool,
    /// size in bytes, 0 for directories
    pub size_bytes: u64,
    /// human readable size, e.g. "1.5 MB"
    pub size_human: String,
    /// modification time in UTC, RFC3339 style, may be null for directories
    pub modified: Option<String>,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SearchResponse {
    pub query: String,
    /// total matches, not limited by max_results
    pub total_matches: u32,
    /// file count, Everything 1.4 leaves the split at zero when request flags are set, so this is null (use count_files instead)
    pub total_files: Option<u32>,
    /// folder count, same Everything 1.4 caveat, null when the split is unavailable
    pub total_folders: Option<u32>,
    pub offset: u32,
    pub returned: u32,
    /// whether another page follows this one
    pub has_more: bool,
    pub elapsed_ms: u64,
    pub results: Vec<FileEntry>,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct CountResponse {
    pub query: String,
    pub total_matches: u32,
    /// file count, null on Everything 1.4 where the split is not reported
    pub total_files: Option<u32>,
    /// folder count, null on Everything 1.4 where the split is not reported
    pub total_folders: Option<u32>,
    pub elapsed_ms: u64,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct StatusResponse {
    /// whether the IPC connection to Everything works
    pub connected: bool,
    /// Everything major/minor version, e.g. "1.4"
    pub everything_version: Option<String>,
    /// whether the Everything index database is loaded
    pub db_loaded: Option<bool>,
    /// total number of items in the index
    pub total_indexed_items: u32,
    /// path of the Everything SDK dll actually loaded
    pub dll_path: String,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone)]
pub struct EverythingServer {
    tool_router: ToolRouter<Self>,
}

impl EverythingServer {
    pub fn new() -> Self {
        Self {
            tool_router: Self::tool_router(),
        }
    }
}

impl Default for EverythingServer {
    fn default() -> Self {
        Self::new()
    }
}

#[tool_router]
impl EverythingServer {
    #[tool(
        description = "用 Everything 全盘搜索文件和文件夹（毫秒级，NTFS 索引）。\
query 使用 Everything 语法：空格=AND，`|`=OR，`!`=NOT，支持通配符、ext:/file:/folder:/path:/size:/dm: 等函数；\
regex=true 时按正则解释。返回名称、父目录、完整路径、大小、修改时间，用 offset/max_results 翻页。"
    )]
    async fn search_files(
        &self,
        Parameters(params): Parameters<SearchParams>,
    ) -> Result<Json<SearchResponse>, String> {
        let started = std::time::Instant::now();

        let options = params.into_options();
        let query_text = options.query.clone();
        let offset = options.offset;

        let result = tokio::task::spawn_blocking(move || everything::query(&options))
            .await
            .map_err(|e| format!("查询任务执行失败: {e}"))??;

        let returned = result.items.len() as u32;
        let has_more = offset.saturating_add(returned) < result.total;

        let results = result
            .items
            .into_iter()
            .map(|item| FileEntry {
                name: item.name,
                path: item.path,
                full_path: item.full_path,
                is_dir: item.is_dir,
                size_bytes: item.size,
                size_human: everything::human_size(item.size),
                modified: item.modified.map(everything::format_unix_utc),
            })
            .collect();

        Ok(Json(SearchResponse {
            query: query_text,
            total_matches: result.total,
            total_files: result.total_files,
            total_folders: result.total_folders,
            offset,
            returned,
            has_more,
            elapsed_ms: started.elapsed().as_millis() as u64,
            results,
        }))
    }

    #[tool(
        description = "只统计 Everything 查询的命中数量（总数/文件数/文件夹数），不返回条目。\
适合先确认结果规模再决定是否用 search_files 翻页。"
    )]
    async fn count_files(
        &self,
        Parameters(params): Parameters<CountParams>,
    ) -> Result<Json<CountResponse>, String> {
        let started = std::time::Instant::now();

        let options = params.into_options();
        let query_text = options.query.clone();

        let counted = tokio::task::spawn_blocking(move || everything::count(&options))
            .await
            .map_err(|e| format!("查询任务执行失败: {e}"))??;

        Ok(Json(CountResponse {
            query: query_text,
            total_matches: counted.total,
            total_files: counted.total_files,
            total_folders: counted.total_folders,
            elapsed_ms: started.elapsed().as_millis() as u64,
        }))
    }

    #[tool(
        description = "检查 Everything 连接状态：是否连通、Everything 版本、索引条目总数、实际加载的 SDK DLL 路径。"
    )]
    async fn everything_status(&self) -> Result<Json<StatusResponse>, String> {
        let started = std::time::Instant::now();

        let status = tokio::task::spawn_blocking(everything::status)
            .await
            .map_err(|e| format!("状态检查失败: {e}"))??;

        Ok(Json(StatusResponse {
            connected: true,
            everything_version: status
                .version
                .map(|(major, minor)| format!("{major}.{minor}")),
            db_loaded: status.db_loaded,
            total_indexed_items: status.total_items,
            dll_path: status.dll_path.display().to_string(),
            elapsed_ms: started.elapsed().as_millis() as u64,
        }))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for EverythingServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                "everything-mcp",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(INSTRUCTIONS)
    }
}
