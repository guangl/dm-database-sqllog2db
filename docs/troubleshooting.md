# sqllog2db 报错与排障手册

适用于 sqllog2db 4.0.0 及本仓库新增系统诊断的 `init`、`validate`、`run` 和 `stats`。先用 `sqllog2db --version` 核对版本，再用终端消息中最具体的词（例如 `existing CSV header differs`）搜索本页。表内保留了可搜索的报错原文片段。路径、行号和底层系统返回的原因会随环境变化。

## 返回码速查

| Return code | Description | 下一步 |
|---:|---|---|
| 0 | 命令完成。`stats` 即使跳过文件或坏记录，也可能正常生成排名或空结果。 | 检查输出条数。统计结果用于核对全量数据时，同时检查 stderr 中的 `scanner: skipping`。 |
| 1 | `run` 完成，但累计了读取、解析或逐条导出错误。即使显示 `Task Completed`，结果也可能缺行，甚至为零行。 | 在摘要 `Errors: … total (… parse, … export)` 中确认错误类型，修复后写入新文件并核对条数。 |
| 2 | 命令失败。可能发生在参数解析、配置、输入发现、预检、导出初始化、写入或关闭阶段。目标文件可能已创建或含部分数据。 | 查看第一条具体报错和末尾原因，按下表修复；导出到新路径验证。 |
| 130 | `run` 捕获 Ctrl+C，结束处理并成功走到中断返回路径。可能没有完成摘要。 | 将当前输出视为部分结果，需要完整数据时从原输入重新导出。 |

在 Bash 或 zsh 中，直接执行命令后立即取 `$?`。下面的 `-o` 请换成本次专用的新文件名，避免覆盖已有结果。PowerShell 使用 `$LASTEXITCODE`。若在命令后接 `| tee`，普通管道的状态可能来自最后一个程序。

```sh
sqllog2db run -v -c config.toml -o retry-01.csv 2>run.stderr
rc=$?
printf 'sqllog2db return code = %s\n' "$rc"
```

`[FAIL]` 表示 `validate` 的配置值检查失败。`[WARNING]`、`[ERROR]`、`[CRITICAL]` 是诊断级别。比如 `stats` 找不到任何输入时可打印 `[WARNING]` 并返回 2。脚本应读取进程返回码。

## 磁盘、文件和网络挂载报错

先看消息末尾的 `(os error N)`，查出操作系统拒绝这次读写的原因；再看消息开头，判断丢的是输入记录、导出数据还是诊断日志。例如 macOS 上 CSV 刷盘遇到磁盘满会报告 `os error 28`，这次命令的返回码是 `2`。配置值非法、CSV 表头不匹配等应用错误只有进程返回码，没有对应的系统错误号。

### 应用诊断码和运行日志

带本次改动的构建会在系统原因后追加可检索的应用码和中文处理建议。例如磁盘写满时，CSV 收尾报错包含以下内容，进程返回 2。

```text
[ERROR] Export error: Write failed result.csv: flush failed: No space left on device (os error 28) [SQLLOG-IO-005] 磁盘空间不足，请检查目标卷剩余空间和文件节点
```

要同时留存终端和文件诊断，在运行用的 TOML 中设置以下内容，然后执行 `sqllog2db run -c config.toml` 或 `sqllog2db stats -c config.toml`。在运行日志中搜索 `SQLLOG-IO-` 可定位系统故障。`[error].file` 用于保存坏记录明细，运行日志使用 `[logging].file`。

```toml
[logging]
file = "logs/sqllog2db.log"
level = "error"
```

| 应用码 | 故障类别 | 应用码 | 故障类别 |
|---|---|---|---|
| SQLLOG-IO-001 | 路径不存在 | SQLLOG-IO-002 | 访问被拒绝 |
| SQLLOG-IO-003 | 目标已存在 | SQLLOG-IO-004 | 路径、名称或链接无效 |
| SQLLOG-IO-005 | 卷空间或文件节点不足 | SQLLOG-IO-006 | 存储配额用尽 |
| SQLLOG-IO-007 | 目标只读 | SQLLOG-IO-008 | 单文件大小超限 |
| SQLLOG-IO-009 | 设备读写失败 | SQLLOG-IO-010 | 文件或设备被占用 |
| SQLLOG-IO-011 | 文件句柄耗尽 | SQLLOG-IO-012 | 连接超时、中断或挂载失效 |
| SQLLOG-IO-099 | 其他 I/O 故障，详见系统或解析器原因 | | |

`init`、`validate`、配置加载期间及运行日志尚未成功打开时，诊断输出到 stderr。未设置日志文件时也可用 `2>run.stderr` 保留终端诊断。运行日志若与导出文件位于同一已满的卷，两者都可能写入失败。日志器会直接向 stderr 报告 `Failed to write application log`，同一段连续写入失败只提示一次。

### 实际终端消息与返回码

下面每一行都用 macOS arm64 上的 sqllog2db 4.0.0 复现。消息省略了时间戳和日志模块名。磁盘满与只读测试使用独立的 16 MiB 临时卷。

| 故障场景 | 终端消息 | 系统错误码 | 进程返回码 | 应该怎么处理 |
|---|---|---|---:|---|
| CSV 刷新缓冲区时磁盘已满 | `[ERROR] Export error: Write failed disk/full.csv: flush failed: No space left on device (os error 28)` | ENOSPC 28 | 2 | 检查输出卷的剩余空间和文件节点。腾出空间或换卷，指定新文件完整重跑。原文件可能只有部分数据。 |
| 在只读卷上生成配置 | `[ERROR] File error: Failed to write file disk/config.toml: Read-only file system (os error 30)` | EROFS 30 | 2 | 用 `init -o` 指向可写目录。若卷意外变为只读，先查挂载状态和存储告警。 |
| 导出时读不到一个输入文件 | `parse failed for 'private.log': Permission denied (os error 13)`，摘要为 `Errors: 1 total (1 parse, 0 export)` | EACCES 13 | 1 | 以运行任务的账号检查原日志的读取权限及父目录的进入权限。恢复后将该批输入重新导出到新文件。 |
| 统计时读不到同一文件 | `scanner: skipping private.log (0 file(s) not yet scanned): Permission denied (os error 13)` | EACCES 13 | 0 | 此文件未计入排名。修复读取权限后重新执行 `stats`，确认已打开的文件数。 |
| 禁止覆盖且 Parquet 目标已存在 | `[ERROR] Export error: Write failed old.parquet: open failed: File exists (os error 17)` | EEXIST 17 | 2 | 换一个输出文件名。只有确认可替换旧文件时才设置 Parquet 的 `overwrite = true`。 |
| 配置路径的中间一级是普通文件 | `[CRITICAL] IO error: Not a directory (os error 20)` | ENOTDIR 20 | 2 | 从父目录开始核对每一级，把误填的普通文件改成目录。 |
| 将目录传给 `validate -c` | `[CRITICAL] IO error: Is a directory (os error 21)` | EISDIR 21 | 2 | 将 `-c` 改成目录中的 TOML 文件全路径。 |
| 配置路径的符号链接循环指向自身 | `[CRITICAL] IO error: Too many levels of symbolic links (os error 62)` | ELOOP 62 | 2 | 用 `readlink` 核对链接指向，直接传入实际配置文件。 |
| CSV 输出名实际是一个现有目录 | `Error: 输出文件不可写: folder.csv` | 预检未显示 | 2 | 将 `-o` 改为目录内的文件名。该消息也可能由权限或只读挂载引起，需要检查现场路径。 |

### 按系统错误号查原因

下表按文件读写过程中常见的系统原因索引。数字顺序为 **Linux（x86_64 / arm64）、macOS**；消息列给出可搜索的英文片段。设备、文件系统、系统语言和挂载驱动会影响实际措辞。除上节标明的实测场景外，条目按系统定义和程序的错误处理路径整理。

| Linux / macOS | 系统符号 | 报错消息片段 | 处理方法 |
|---|---|---|---|
| 28 / 28 | ENOSPC | `No space left on device` | 对输出父目录执行 `df -h .`（先切换到该目录）；Linux 再查 `df -i .`。若在容器或 NAS 上运行，核对实际挂载卷。恢复后另选新文件重跑。 |
| 122 / 69 | EDQUOT | `Disk quota exceeded` / `Disc quota exceeded` | 即使卷还有空间，也应检查执行账号、共享目录或项目配额。释放该配额范围内的空间，或由管理员调整限额。 |
| 5 / 5 | EIO | `Input/output error` | 确认报错指向输入盘还是输出盘，查看对应时间的操作系统和存储设备日志。输入读取失败时优先使用已校验副本；输出写入失败时改用健康卷，重跑后核对行数。 |
| 30 / 30 | EROFS | `Read-only file system` | 核对卷和容器绑定挂载的写入模式。将结果移至可写卷；卷因故障转为只读时先处理存储故障。 |
| 27 / 27 | EFBIG | `File too large` | 核对文件系统单文件上限和进程文件大小限制（Unix 可查 `ulimit -f`）。按输入批次输出为多个文件或换用支持大文件的卷。进程若被文件大小限制信号终止，shell 可显示信号对应的状态。 |
| 13 / 13 | EACCES | `Permission denied` | 核对执行账号、文件 ACL 和父目录权限。读取文件需要可读且目录可进入，创建文件需要父目录可写且可进入。网络共享还需核对服务端授权。 |
| 1 / 1 | EPERM | `Operation not permitted` | 核对文件保护标志、执行进程的系统访问授权。macOS 可先在该账号自己的可写目录复测。 |
| 2 / 2 | ENOENT | `No such file or directory` | 检查工作目录、路径拼写、轮转后的文件和挂载点。配置或输入预检也可能只显示 `Configuration file not found` 或 `日志路径不存在`。 |
| 17 / 17 | EEXIST | `File exists` | 核对同名 Parquet 文件、目录及是否有另一任务使用该输出名，为本次运行选择唯一文件名。 |
| 20 / 20 | ENOTDIR | `Not a directory` | 路径中本应是目录的位置出现了普通文件，修正该级路径。 |
| 21 / 21 | EISDIR | `Is a directory` | 配置、错误明细和导出目标都需要文件名；检查是否只传了目录。 |
| 36 / 63 | ENAMETOOLONG | `File name too long` | 缩短过长的单级名称或整个路径，将输出放到较浅的目录。 |
| 40 / 62 | ELOOP | `Too many levels of symbolic links` | 检查嵌套链接，改用实际文件路径。 |
| 24 / 24 | EMFILE | `Too many open files` | 当前进程用尽文件描述符。核对进程打开的文件和启动环境的 `ulimit -n`，排查未关闭的句柄。 |
| 23 / 23 | ENFILE | `Too many open files in system` | 系统文件表达到上限。检查整机句柄占用及异常进程，再按需要调整系统资源。 |
| 16 / 16 | EBUSY | `Device or resource busy` / `Resource busy` | 确认对应卷或设备是否正被卸载、维护或独占，待操作结束或使用独立输出路径。 |
| 6 / 6 | ENXIO | `No such device or address` / `Device not configured` | 核对移动盘、虚拟卷或存储设备是否在线，恢复挂载后重新打开文件。 |
| 116 / 70 | ESTALE | `Stale file handle` / `Stale NFS file handle` | NFS 文件或共享已被替换，旧句柄失效。确认共享端路径与挂载状态，重新打开稳定副本再处理。 |
| 110 / 60 | ETIMEDOUT | `Connection timed out` / `Operation timed out` | 网络卷操作超时。检查共享服务器、链路和挂载状态；可将输入复制到本地后核对大小或校验值，再导出。 |
| 104 / 54 | ECONNRESET | `Connection reset by peer` | 共享连接被对端重置。检查服务端会话是否中断，恢复连接后核对输入副本和部分输出。 |

Linux 数字可对照内核的[基础错误号](https://raw.githubusercontent.com/torvalds/linux/master/include/uapi/asm-generic/errno-base.h)和[扩展错误号](https://raw.githubusercontent.com/torvalds/linux/master/include/uapi/asm-generic/errno.h)。macOS 数字已用本机的 `errno` 与 `strerror` 核对。

### Windows 系统错误号

Windows 终端的 `os error N` 使用 Win32 编号，文字会随系统语言变化。例如 Windows 的 5 表示访问被拒绝；在 Linux 和 macOS，5 对应设备 I/O 错误。下表给出可用于查询的系统符号。

| Win32 码 | 消息对应的系统符号 | 含义与处理 |
|---|---|---|
| 2 / 3 | ERROR_FILE_NOT_FOUND / ERROR_PATH_NOT_FOUND | 文件或父路径不存在。核对文件名、盘符和任务运行账号可访问的 UNC 路径。 |
| 5 | ERROR_ACCESS_DENIED | 访问被拒绝。核对运行账号的 NTFS 权限及共享权限。 |
| 19 | ERROR_WRITE_PROTECT | 介质写保护。改用可写卷，核对介质或挂载策略。 |
| 32 / 33 | ERROR_SHARING_VIOLATION / ERROR_LOCK_VIOLATION | 文件被其他进程占用或部分区域被锁定。确认占用程序已关闭文件，或导出到新路径。 |
| 39 / 112 | ERROR_HANDLE_DISK_FULL / ERROR_DISK_FULL | 目标卷已满。检查实际输出盘的空间和配额，恢复后重新导出。 |
| 80 / 183 | ERROR_FILE_EXISTS / ERROR_ALREADY_EXISTS | 同名对象已存在。核对目标类型，选择新文件名。 |
| 23 / 29 / 30 / 1117 | ERROR_CRC / ERROR_WRITE_FAULT / ERROR_READ_FAULT / ERROR_IO_DEVICE | 分别表示校验、写入、读取、设备 I/O 故障。查看系统事件日志和存储告警，用健康副本或目标盘重试。 |

已按微软文档核对 Win32 编号。Windows 场景未在本机执行。[系统错误码 0–499](https://learn.microsoft.com/en-us/windows/win32/debug/system-error-codes--0-499-) · [系统错误码 1000–1299](https://learn.microsoft.com/en-us/windows/win32/debug/system-error-codes--1000-1299-)

### 同一个系统错误会让命令返回什么

| 出错位置 | 可见消息片段 | 进程返回码及影响 |
|---|---|---|
| 读取配置、写配置、打开运行日志 | `IO error`、`Failed to write file`、`Failed to create directory` | 2，命令终止。日志文件打开失败也可能套用创建目录的消息。 |
| 预检、枚举输入目录 | `无法创建输出目录`、`输出文件不可写`、`Failed to read directory` | 预检或目录枚举失败为 2。旧版前两条省略底层编号，带应用诊断的构建会附加具体系统原因。glob 遍历仍可能跳过无权访问的条目；怀疑漏文件时，显式传入该目录或文件检查。 |
| 打开或读取已发现的输入文件 | `parse failed for`、`skipping malformed record`、`scanner: skipping` | 其余步骤成功时，`run` 返回 1，`stats` 返回 0。检查跳过的文件和行号。 |
| 打开导出文件、读取或写入 CSV 表头、初始化写入器 | `open failed`、`read CSV header failed`、`write header failed`、`initialize writer failed` | 2，尚未完成导出。 |
| 写 CSV 数据或 Parquet 行组 | `write failed`、`write row group failed` | 逐条处理累计写入错误、最终收尾成功时为 1。最终行组或关闭阶段再次失败时为 2。 |
| 刷新 CSV 或关闭 Parquet | `flush failed`、`finalize failed` | 2。缓冲写入可到此时才发现故障。CSV 可能残缺，Parquet 可能缺尾部元数据。 |
| 写解析错误明细 | `Failed to write error log` | 记录写入故障，保留原任务返回码。解析错误仍计数，但明细文件可能缺失或不完整。 |
| 已打开的运行日志后续写盘失败 | 新版在 stderr 报告 `Failed to write application log`，4.0.0 原版可能没有额外消息 | 进程返回码由主任务决定。如运行日志在导出中途断更，检查日志卷并对照 stderr 与导出结果。 |

## 命令、配置和初始化

本节各项在命令终止时均返回 **2**。修复配置后执行 `sqllog2db validate -c config.toml`。看到 `Configuration valid.` 表示配置通过校验，输入可读和输出可写仍需用实际命令确认。

| 报错原文或字段 | 原因和解决方法 |
|---|---|
| `unexpected argument`、`unrecognized subcommand`、`a value is required`、`cannot be used with`、`invalid value` | 按 `sqllog2db <子命令> --help` 核对选项和必需的值。只选用 `-v` 或 `-q` 之一。`stats --top` 使用 1 到 4294967295 之间的整数。 |
| `Configuration file not found` | 核对工作目录、`-c` 和环境变量 `SQLLOG2DB_CONFIG`。可用 `sqllog2db init -o config.toml` 创建配置。仅在没有指定配置且默认文件缺失时，`run` 和 `stats` 才使用内置默认值。 |
| `Failed to parse configuration file` | 按 TOML 原因定位行列。检查引号、重复键、必需字段、字段类型和枚举拼写。例如 `compression` 使用 `"zstd"`、`"snappy"` 或 `"uncompressed"`。遇到 `unknown field` 时对照配置参考迁移旧字段，包括过滤器的 `enable`、`[filter.sql]` 和 `[filter.indicators]`。 |
| `min_runtime_ms must be a non-negative finite number` | 过滤器的耗时下限必须是有限的非负毫秒数。删除负值、`nan` 或 `inf`，例如改为 `min_runtime_ms = 1000`。 |
| `Invalid log level`、`logging.file`、`logging.retention_days` | 日志级别可选 `trace/debug/info/warn/error`。文件路径须含非空白字符，仅需终端日志时可省略 `file`。保留天数取 1–365。 |
| `sqllog.path`、`sqllog.inputs` | 删除旧键 `path`，在 `[sqllog]` 下写 `inputs = ["sqllogs/*.log"]`。数组至少有一项，每项都应是非空白路径或模式。 |
| `At least one exporter must be configured` | 为 `run` 或 `validate` 配置 `[exporter.csv]` 或 `[exporter.parquet]`；单次运行也可用 `run ./sqllogs -o result.csv`。`stats` 无需导出器。 |
| `--output` / `expected a .csv or .parquet filename` | `run -o` 按后缀选择格式。指定完整文件名，如 `-o result.parquet`。 |
| `exporter.csv.file`、`exporter.parquet.file`、`error.file` | 给对应配置段填写非空白文件名。解析错误明细使用独立文件，并先创建其父目录。 |
| `exporter.parquet.row_group_rows` | 每个行组的最大记录数须为正整数，例如 `65536`。 |
| `exporter.csv` / `at least one of overwrite or append must be true` | 选择覆盖或追加。整批重跑优先使用新文件名和 `overwrite = true`；确实要追加同列数据时设置 `append = true`。 |
| `output.fields` / `unknown field` | 按报错里的 `valid fields` 修正列名，例如 `sql`、`normalized_sql`。追加已有 CSV 时还要核对列顺序。 |
| `--from`、`--to`、`stats.from`、`stats.to` / `格式不合法`、`must be <=` | 使用有效日期 `2026-12-01` 或整秒 `"2026-12-01 08:30:00"`，起点不晚于终点。两端均包含。时间参数省略毫秒和时区，含空格时加引号。 |
| `无效格式` / `must be 'parquet' or 'csv'` | `init -i` 的格式问答只接受小写 `parquet`、`csv`，回车采用 Parquet。连续三次无效会退出，重新运行向导即可。 |
| `Configuration file already exists` / `File already exists` | `init` 正在保护已有配置。换用 `sqllog2db init -o config.new.toml`。确认要替换原配置时才用 `init --force`，此选项仅用于初始化配置。 |
| `Failed to create directory`、`Failed to get parent directory`、`Failed to write file`、`IO error` | 先确定报错路径是配置还是运行日志。检查父目录可进入、可写，目标是文件且磁盘有空间。运行日志文件打开失败也可能显示为创建目录失败。配置读取失败还需确认文件可读且内容为 UTF-8；交互向导遇到 I/O 错误时检查终端输入输出。 |

配置键、可导出列和旧配置迁移示例见[配置参考](config-reference.md)。

## 输入发现与预检

| 报错原文 | Return code | 原因和解决方法 |
|---|---|---|
| `日志路径不存在` / `Path not found` | 2 | 核对运行目录、挂载点及完整路径。命令行位置参数和 `-i` 会一起替换配置中的整组输入。 |
| `扫描日志路径失败` / `Invalid path` / `invalid glob pattern` | 2 | 看后续原因。普通路径须指向文件或目录。glob 的方括号需配对；在 shell 中用引号包住模式，例如 `'sqllogs/**/*.log'`。 |
| `Failed to read directory` | 2 | 检查报错中具体子目录的读取和进入权限，确认扫描过程中目录仍存在。可先用单个已知文件隔离问题。 |
| `No .log files found in directory`、`No .log files matched glob pattern`、`未找到 .log 文件` | 单项警告；最终无文件见下一行 | 目录递归扫描和 glob 都只收取小写 `.log` 文件。检查后缀和目录层级；其他后缀可直接传单文件路径。配置中的运行日志和错误明细会从最终输入中排除。 |
| `No log files found matching inputs` / `Stdin pipe mode is not supported on Windows` | 2 | 给出至少一个可读日志文件。`stats` 需要文件。在 Unix 上，`run` 发现文件列表为空且 stdin 非终端时会尝试读取 stdin。若管道为空或只有空白，程序返回 2 并保留已有导出文件。Windows 请先把管道数据保存为文件。 |
| `无法创建输出目录`、`输出文件不可写` | 2 | 核对输出父路径中的每一级都是目录、挂载可写、目标文件未被占用。换到当前账号可写的目录并指定文件名。 |

## 已找到文件，但打开或解析失败

| 报错原文 | 影响 | 解决方法 |
|---|---|---|
| `parse failed for`、`scanner: skipping`，后接 `file not found or inaccessible`、`IO error` 或系统错误 | 打开失败时整个文件被跳过。扫描时的 I/O 错误也可出现在逐条诊断中。 | 按诊断中的路径检查执行账号是否能读文件；如日志正在轮转或网络卷断开，用固定的本地副本重试。 |
| `skipping malformed record` / `SQL log: invalid format at line` | SQL 日志记录解析失败，该条被跳过。 | 从原文件取报错行及相邻续行，检查是否截断、混入其他日志或编码损坏。确认源编码后用副本验证转换结果，保留原始文件。 |
| `driver log: invalid format at line` / `unknown driver log format` | 驱动格式识别或记录字段解析失败。 | 查看 `line`、`offset` 和 `raw`。例如 `unterminated level header`、`bad tid` 或 `unterminated method args` 可分别定位到日志头、线程号或方法参数；检查采集时是否拆行或截断，再核对驱动类型。 |
| `input support is disabled` / `enable the … feature` | 当前二进制缺少对应解析器，该文件被跳过。 | 默认构建支持 DM SQL 和 JDBC。DM Provider 需带 `driver-dm-provider` 的构建；从本版本源码执行 `cargo build --release --locked --features all-parsers` 可生成含全部适配器的二进制，随后用生成的程序复测。 |

以上读取或解析失败在 `run` 正常收尾时计入 **1**。同类失败在 `stats` 中记录警告，扫描完成后仍返回 **0**。`stats` 输出“其中 [ORA] 为 0 条”或“均在所选时间范围之外”时，先看已打开文件数、读取或解析失败次数，再检查标签和时间范围。

**查找具体坏记录。** 在配置中加入以下段落，然后用 `run -v -c config.toml` 导出。有解析错误且明细成功写入时，摘要中的 `Error log:` 会给出路径。

```toml
[error]
file = "parse-errors.txt"
```

4.0.0 的输入适配器将文件打开和记录解析失败统一计为 `parse_failed`。虽然详细摘要还列出 `encoding_error` 和 `field_missing` 对应的计数，定位应以具体诊断为准。每次最多保存前 10,000 条，单条原因最多 512 个字符。正常收尾且有明细时会覆盖该文件。没有新明细时旧文件可能仍在，应核对本次摘要。逐条导出写入失败请查看 stderr。

## CSV 和 Parquet 导出

终端常以 `Export error: Write failed <路径>` 开头，后面是失败阶段。**初始化或收尾失败返回 2**；逐条写入遇到可恢复错误会继续处理，成功收尾后返回 **1**。同一条 Parquet 行组报错可能出现在两个阶段。

| 原因片段 | 发生了什么 | 解决方法 |
|---|---|---|
| `create dir failed`、`open failed` | 导出器无法创建目录或打开目标。Parquet 的 `overwrite = false` 会拒绝同名文件。 | 检查父目录和系统原因。`File exists` 时换用新文件名；`Permission denied` 时确认执行账号对该位置有写权限。 |
| `output refers to` | 导出、诊断日志、输入或配置文件指向同一文件。 | 为导出文件和诊断日志分别指定独立路径，检查软链接与硬链接。 |
| `read CSV header failed`、`existing CSV header differs from export columns` | 追加模式读取旧表头失败，或列名、顺序与当前导出不一致。 | 检查文件可读性，核对 `output.fields`、性能指标列和 `normalized_sql`。保留旧文件，改用新文件导出。 |
| `write header failed`、`write failed`、`flush failed` | CSV 写表头、数据或刷新缓冲区失败。 | 检查可用空间、磁盘配额、挂载和系统原因。修复后将同一批输入完整写入新 CSV，避免向部分结果重复追加。 |
| `initialize writer failed`、`build record batch failed`、`write row group failed`、`finalize failed` | Parquet 初始化、组装列数据、写行组或关闭文件失败。收尾失败可能导致文件缺少尾部元数据。 | 按末尾 Arrow/Parquet 或 I/O 原因排查。先用一个输入和新路径重试；若稳定复现组装错误，保留列配置和脱敏样例。重新导出后用 Parquet 阅读器确认文件可打开、行数符合预期。 |
| `not initialized`、`Export failed`、`fatal export error` | 写入器未就绪或导出遇到不可恢复错误；致命错误返回 2。 | 优先找更早的初始化或写入诊断。`not initialized` 在正常命令中持续出现时，记录版本、格式和最小复现配置交给维护者。 |
| `finalize failed during loop error cleanup` | 主循环失败后，清理时再次写盘失败；终端还会报告原始错误。 | 同时保留两条原因，检查目标卷状态，重新导出后再使用结果文件。 |

## 会影响结果的警告

以下警告本身不产生独立返回码，最终状态由同一命令中的其他错误决定。

| 消息片段 | 影响和处理 |
|---|---|
| `Failed to write error log` | 解析明细未成功写出。为 `[error].file` 预建可写父目录，保留 stderr，换新明细路径重跑。 |
| `Transaction-level filters with stdin: pre-scan disabled` / `Degrading to per-record matching` | stdin 无法预扫描事务 ID，同一事务可能只输出部分记录。需要完整事务时，将原始输入保存为普通文件后重跑。 |
| `Pre-scan: failed to parse`、`Pre-scan: skipping malformed record`、`Pre-scan: skipping file with non-UTF8 path` | 事务预扫描漏掉文件或记录，可能影响整笔事务的选取。修复可读性或记录格式；对非 UTF-8 文件名，用可读的 UTF-8 路径保存副本再处理。 |
| `replace_parameters: param count mismatch` | 绑定参数数目与 SQL 占位符个数不同，本条无法完成参数替换。按同一会话和语句核对参数记录、占位符形式以及日志是否截断。 |
| `logging already initialized` | 进程已有日志器，本次请求的日志配置被忽略。嵌入调用时在进程入口统一初始化；命令行可在独立进程中重试。 |
| `Will overwrite existing configuration file` | `init --force` 将替换现有配置。需要保留两份时，给 `init -o` 指定新的配置文件名。 |

向维护者反馈时，请附程序版本、子命令、返回码、第一条完整报错及其底层原因。遇到解析问题，再附触发错误的最短脱敏记录并保留换行、分隔符和编码；遇到导出问题，附导出器配置、列顺序及文件是否已存在。
