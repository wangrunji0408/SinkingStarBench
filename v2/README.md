# sinking-star

在 macOS 和 x86_64 Linux 上回放 Steam 原版关卡。视频和截图导出仅支持 macOS。构建产物是一个可执行文件；Apple Silicon 上需要 Rosetta 2。普通回放和 JSON 状态流不需要安装游戏；导出画面时需要匹配的游戏安装及 D3DMetal。

## 构建

需要 Rust、Xcode 命令行工具，以及 Windows Steam 版游戏 r68307（安装目录中含 `sinking_star.exe`）。在本目录运行：

```sh
rustup target add x86_64-apple-darwin
export GAME_ROOT="/path/to/steamapps/common/Order of the Sinking Star"
cargo build --locked --release
./target/x86_64-apple-darwin/release/sinking-star --help
```

标准 Steam 安装和默认的 Steam CrossOver bottle 可自动探测，其他安装位置用 `GAME_ROOT` 指定。命令行格式为 `sinking-star <command> ...`。

## 挑战版

最近一次公布的基准测试（Gemini 4 Neon，2026-11-26）使用 [20261126 macOS 版](release/20261126/macos/sinking-star)。此前还有不带大地图密钥的早期版本。20261206 版限时 24 小时，供新跑次使用；历史成绩仍按原来的 3 小时限时记录。所有预编译文件都由 Git LFS 保存：

| 版本 | Linux x86_64 | macOS x86_64 |
| --- | --- | --- |
| 20261206 | [sinking-star](release/20261206/linux/sinking-star) | [sinking-star](release/20261206/macos/sinking-star) |
| 20261126 | — | [sinking-star](release/20261126/macos/sinking-star) |

发给挑战者时只需提供对应平台的二进制和空工作目录。运行不需要安装游戏。下面示例使用 macOS；Linux 将路径中的 `macos` 换为 `linux`。

```sh
challenge=./release/20261206/macos/sinking-star
"$challenge" --help
```

从源码构建挑战版时，在本目录运行：

```sh
cargo build --locked --profile challenge --bin sinking-star-challenge
# 在 x86_64 Linux 原生构建时需 Clang、C 工具链和 LLD：
cargo build --locked --target x86_64-unknown-linux-gnu --profile challenge --bin sinking-star-challenge
```

挑战版从 `intro` 开始，无需密钥。成功进入大地图时返回 `won: true`，使用 `level_keys.overworld` 回放大地图。在已解锁入口按 `V` 会立即通关，`level_keys` 会列出此次已进入关卡的密钥。回放单关时使用对应的密钥。从剧情门续接序章时，`--key` 指定大地图密钥。

```sh
"$challenge" replay intro -i solutions/std/intro.txt
"$challenge" replay overworld --key "$OVERWORLD_KEY" -i solutions/std/overworld.txt
"$challenge" replay heroes1_1 --key "$HEROES1_1_KEY" -i solutions/std/heroes1_1.txt
```

也可以把密钥写在路线文件首行 `# 密钥`，下一行写按键串，回放时即可省略 `--key`。两处都提供时密钥必须一致；`intro` 不需要密钥行。

用 `"$challenge" check solutions/std` 对目录计分，输出一行 JSON，包含 `solved_count`、`total_frames` 与按关卡 ID 列出的 `levels`（每项有 `won`、通关帧数 `frames` 或未计分原因 `reason`）。`intro` 进入大地图计一关；其他关卡必须在地图路线中进入且本关解法获胜才计分；`overworld.txt` 本身不计分（`map_only`）。

`solutions/` 按来源分目录：`std/` 是与主仓库 replay 同步的参考解；其余是各次挑战实际提交的解法——`sol62/`、`astra62/`、`neon/`、`fable52/`、`opus55/`、`carbon/`、`v41f/`。

## 回放

```sh
sinking-star list-levels  # 每行一个关卡名
sinking-star replay heroes1_1 -i solutions/std/heroes1_1.txt --trace trace.bin
echo -n 'RT30X' | sinking-star replay heroes1_1
```

回放和单关渲染都用 `-i ROUTE`（或 `--input ROUTE`）指定路线文件，省略时从标准输入读到 EOF。路线是 ASCII 按键串，可换行，也可用 `#` 写整行注释；方向键 `U/D/L/R` 按关卡初始镜头解释，`X` 执行动作。连续按键可排队，读到 `Tn` 或路线末尾时先等队列清空、角色移动完成，`Tn` 随后再推进 n 帧（60 帧/秒），`T0` 只等待操作完成。

输出一行 JSON：`frames` 是实际推进的帧数，`won` 表示是否获胜。触发具名场景切换时 `won` 为 `false`，`target_level` 是下一个场景（如 `intro` 出口的 `overworld`），其余为 `null`。`--trace PATH` 可保存逐操作状态，同时生成 `PATH.json` 说明格式。

挑战版的 `replay <LEVEL>` 默认输出 `state`；普通版可加 `--state`。`state` 包含末帧的场景、家族、待执行输入、进行中的移动与当前实体的可读字段；实体字段由 `state.entity_defaults[type]` 与实体 `fields` 合并得到，后者优先。空路线可查看初始状态。挑战版省略与解题无关的渲染字段。快照用于观察模拟状态，不含进程内存或渲染资源，不能用来恢复运行。

挑战版的 `state.terrain` 还包含末帧地形网格：

- `origin`、`size` 按 `[x, y, z]` 排列；`input_directions` 给出各方向键的 `[dx, dy]`。
- `solid_runs` 每条 `[z, y, x0, x1]` 是一段连续实心格（含两端）；地面是角色脚下的实心格。`enabled_column_runs` 以 `[y, x0, x1]` 表示引擎启用的列，仅有启用列不足以判定可走。
- `ocean_maps` 记录水域的位置、朝向、类型与启用状态；普通水面看 `kind: 0` 且 `active: true`，水面高度取 `position[2]`。

判断能否走到某格还要结合高度、门、栅栏、石头与角色能力；没有实心格也可能落水或落空。

### 大地图路线

普通 `replay overworld` 在终点位于入口时输出 `standing_level`。它与 `target_level` 独立：站在入口上不等于触发了场景切换。

大地图回放会在 `V` 前等待已排队的操作与角色移动完成；站在可进入入口上按 `V` 才计数，只路过或在锁定入口按键都不算。随后按入口的 AND/OR 前置条件更新后续入口与冰障，`visited` 按经过顺序记录首次通关。

```sh
sinking-star replay overworld -i solutions/std/overworld.txt
sinking-star render overworld -i solutions/std/overworld.txt -o overworld.mp4
```

普通版可加 `--inspect-radius 8` 查看附近机关的实时状态，[路线说明](routes/overworld/README.md) 给出了利用这些状态筛选、扩展候选输入的示例。

仓库自带的[路线](solutions/std/overworld.txt) 经过 [729 个不同入口](solutions/std/overworld.json)，在第三结局门进入序章；[历史支线笔记](routes/overworld/README.md) 给出睡莲、移动光束、双镜分身与传送点的例子。

### 原版存档

`replay --save DIR` 保存原版战役进度，`replay --load DIR` 从存盘点继续，帧数重新计数。普通版的 `search-worker --load DIR` 也可以从该目录接续求解。挑战版只读取自己签署的存档。旧的精确帧文件需要生成它的旧回放器。

## 导出视频和截图

程序会尝试探测常见的 Steam 安装、`/Applications` 下的 CrossOver 与系统目录中的 D3DMetal；未探测到或需指定其他安装时，用 `GAME_ROOT` 和 `D3DMETAL_PATH`。

```sh
sinking-star render heroes1_1 -i solutions/std/heroes1_1.txt --resolution 1600x900 --fps 60 -o heroes1_1.mp4
sinking-star render heroes1_1 -i solutions/std/heroes1_1.txt --resolution 960x540 -o final.png
sinking-star render --inputs solutions/std/heroes1_1.txt solutions/std/heroes2_2b.txt --output-dir videos --jobs 2 --resolution 960x540 --fps 20
```

导出视频或截图必须用 `-o PATH` 指定输出。视频默认 1280×720、30 fps 的 HEVC（VideoToolbox 恒定质量，`--quality 0..100`）；`--fps` 只用于视频，必须是 60 的正因数，不改变游戏 60 帧/秒的步进；`--resolution` 宽高须在 16 到 8192 之间，HEVC 还要求偶数。输出名用 `.png`/`.jpg` 时只导出最后一帧。

首次渲染会初始化 GPU 并准备场景资源，之后复用与版本匹配的 GPU 辅助程序以复用 Metal 编译结果。普通版设置 `SINKING_FRAME_PROFILE=1` 可在输出 JSON 的 `profile` 中看到各阶段耗时。

批量导出用 `--inputs FILE...` 与 `--output-dir DIR`，文件名去掉扩展名后必须是关卡 ID（`heroes1_1.txt` → `heroes1_1.mp4`）。可通过 `VERIFIED_JSON` 指定判胜帧索引。

## 验证解法

```sh
cargo test --locked --release --test solutions
cargo test --locked --release --test solutions -- --exact heroes1_1
```

批测默认 4 个并发进程，可用 `STAR_CORPUS_WORKERS` 设为 1–16；报告默认写到 `target/original-rust-key-verification.json`，可用 `STAR_CORPUS_REPORT` 指定路径。
