# Voxlet 架构与职责

[文档导航](README.md) · [项目愿景](VISION.zh-CN.md) · [源码地图](../AGENTS.md)

判断一段逻辑放在哪里，先去掉具体的产品和角色。所有宿主都必须同样执行的解码、动作求值、指令回执和绘制属于引擎。根据源稿选择如何制作、校验和修订素材属于创作工具。预设穿什么、演员先后做什么、界面推荐哪个案例由内容和应用决定。

## 依赖方向

| 层 | 入口 | 负责的决定 |
|---|---|---|
| 格式 | [format](../crates/voxlet-format/src/lib.rs) | 场景、资产包和分镜的可交换数据，版本与兼容校验 |
| 运行 | [sim](../crates/voxlet-sim/src/lib.rs) · [gpu](../crates/voxlet-gpu/src/lib.rs) | 模拟器推进演员和动作，生成帧数据。渲染器绘制并管理需要历史的粒子和特效 |
| 制作 | [compiler](../crates/voxlet-compiler/src/lib.rs) · [authoring](../crates/voxlet-authoring/src/lib.rs) | 编译器把配方转换成资产。创作层跟踪修订、隔离试改、检查和恢复 |
| 接入 | [ffi](../crates/voxlet-ffi/Cargo.toml) · [protocol](../packages/protocol/src/index.ts) · [Web](../packages/web/) · [React Native](../packages/react-native/) | 桥接平台、加载运行时、传递指令、返回状态。纯播放版不需要附带编译器 |
| 工具和产品 | [命令行](../crates/voxlet-cli/) · [Studio](../apps/studio/) · [桌宠](../apps/desktop-pet/) | 分别负责文件与自动化、交互演示、桌面窗口和输入 |
| 内容 | [官方示例](../examples/) · [可选展示](../showcase/NOTICE.md) | 作品、角色、配色、动作含义、演出及分发范围 |

网页应用通过开发组件调用引擎。命令行直接组合 Rust 模块，无需网页运行环境。引擎、可发布的开发组件和打包工具不加载应用代码。使用网页或移动端编译功能时，由宿主选择 `web-compiler` 或 `native-compiler`。

## 从代码定位职责

- **角色执行了什么。** [指令入口](../crates/voxlet-sim/src/dispatch/mod.rs)同时服务普通调用和需要回执的调用。两者共用一次写入。[演员操作](../crates/voxlet-sim/src/dispatch/actors.rs)区分显式卸下和恢复默认，[回执](../crates/voxlet-sim/src/receipt.rs)记录每个目标的执行结果。最终画面还受镜头和动作过渡影响，需要读取[实际观测](../crates/voxlet-sim/src/observation.rs)。
- **这一帧怎么画。** 模拟器按[方向](../crates/voxlet-sim/src/skeleton/direction.rs)选择表现，按[动作时钟](../crates/voxlet-sim/src/skeleton/sampling.rs)采样，结合[参数驱动](../crates/voxlet-sim/src/skeleton/drivers.rs)求出姿态。渲染器分别负责[检查并上传](../crates/voxlet-gpu/src/upload.rs)、[管理形变](../crates/voxlet-gpu/src/transition.rs)和[离屏读回](../crates/voxlet-gpu/src/headless.rs)。
- **哪些是默认约定。** 宿主声明的有效动作映射优先。旧指令的名称匹配规则集中在[智能体默认行为](../crates/voxlet-sim/src/agent_rt/defaults.rs)。Studio 的连播顺序和推荐设置放在[演示预设](../apps/studio/src/registries/agentPresets.ts)。[场景配方](../crates/voxlet-compiler/src/csg/presets.rs)和[可选挂件预设](../crates/voxlet-compiler/src/pipelines/mesh/sockets/presets.rs)只参与相应的编译流程。
- **智能体如何调用。** [命令行会话](../crates/voxlet-cli/src/commands/mcp.rs)处理连接、请求和当前场景。[工具声明](../crates/voxlet-cli/src/commands/mcp/definitions.rs)、[位置与镜头](../crates/voxlet-cli/src/commands/mcp/spatial.rs)、[转换](../crates/voxlet-cli/src/commands/mcp/convert.rs)各自维护。转换后的场景通过校验，且已启用的渲染器接受上传后，才会替换当前会话中的场景。

## Studio 内的边界

[主入口](../apps/studio/src/App.tsx)连接当前舞台、选择和面板。[播放模块](../apps/studio/src/playback/index.ts)处理场景初值、分镜事件和时间采样，不依赖界面组件或本地存储。[工程模块](../apps/studio/src/features/projects/useStudioProjects.ts)负责收集当前状态、检查修订、保存和重开。[改色窗口](../apps/studio/src/features/recolor/ColorDialog.tsx)接收预览数据并提交候选结果，由工程模块决定能否应用。

[角色实例](../crates/voxlet-sim/src/actor_runtime.rs)持有自己的动作时钟、参数、装配和分层修改。删除实例时，后续角色连同这些状态一起移动，查找表按原顺序更新。时间跳转会重置姿态、转场和临时调色，保留显式动作、挂件、参数和图层修改，复用已编译的骨架、路径和静态资产。多角色工程通过 `getActorOverrides()` 一次读取[显式修改](../crates/voxlet-sim/src/actor_edits.rs)，按角色标识恢复，焦点只用于编辑器显示和默认分镜绑定。

离线渲染通过 `try_upload_bundle` 确认设备接受了新素材才切换模拟器。设备拒绝素材时，单次渲染返回错误，批处理会记录失败的条目、跳过后续渲染和计时并继续处理其他条目。

[顶栏演示](../apps/studio/src/features/showcase/sequences.ts)作用于当前舞台。连播使用与分镜相同的事件，派发时绑定当前演员。停止演示会取消未执行的步骤。实时输入和正在变化的镜头不会写进工程。案例预览和导出使用[独立舞台](../apps/studio/src/features/projects/performance.ts)，按同一份分镜重放，彼此不共用已经推进的模拟状态。

## 沿一次操作追踪数据

1. **打开角色。** 可编辑实体的 `entity.json` 决定部件和动作，`checks.json` 决定试改规则。加载后应读取当前实例的可用动作和挂点。列表缩略图、展示名和文件名只用于寻找素材。
2. **更换装备。** 用户选择右手配件，应用提交指令。模拟器检查目标并返回该实例的实际状态。显式卸下和恢复默认是两个选择。存档只保存用户覆盖，重新打开时先恢复初值，再应用零时刻的分镜。
3. **播放效果。** 可编辑演出由 `storyboard.json` 的有序事件决定。宿主推进到事件边界，按文件顺序提交同刻指令，模拟和渲染各自管理动作及效果的后续寿命。重播从新状态开始，详见[时钟规则](ANIMATION.md#export-at-exact-event-times)。实时输入、指令订阅和未结束的拖尾不会自动变成分镜。
4. **修改和恢复。** 两名演员可共享源稿。只改一名演员时，其引用转到独立源稿，另一名仍引用原稿。恢复时验证源稿、修订、规则和编译结果，再替换当前作品。参见[工程说明](studio/export.md)。

## 粒子原型与动作

场景按部件保存基础粒子和关节绑定。骨骼轨道记录局部变换，表情等局部形变只记录受影响的粒子及其偏移。播放时，[模拟器](../crates/voxlet-sim/src/skeleton.rs)先求出父子关节联动后的完整姿态。例如尾根转动时，尾尖即使没有独立关键帧也会跟随。

[渲染器](../crates/voxlet-gpu/src/surfel_rt/pose.rs)按目标缓冲区比较骨骼矩阵、形变权重和各部件的绘制参数。相同内容跳过写入，分散的变化合成从首个变化字到末个变化字的一次写入。首帧和重新分配后写入完整参数。倒放、跳转或切换视角直接使用目标时刻的姿态，不依赖此前帧的播放顺序。

常规动画只在有活动权重时读取局部形变表。碎裂或聚拢开启时，绘制参数才需要跟随部件中心和范围变化。每帧的可见性判断仍使用当前姿态的边界。

网页特效可以调用 `getActorJoints(actorId)` 获取同一帧的世界坐标和动作参数。引擎从已经完成的帧中返回关节，跳转或编辑使采样失效时返回空值。需要精确粒子边界或位移对比时使用 `getActorPose`，它会逐点计算选区。较早的网页运行时只有完整姿态接口，网页组件在这些版本上沿用完整查询。

同一渲染器切换场景时，部件标识用于找到候选项。只有基础粒子逐字相同才复用只读显存，绑定、边界和形变仍取自新场景。切换到可编辑模式时重新建立可写缓冲。整个设备销毁后不会保留场景。

### 从网格到演出

二维画格用[隐式粒子网格](../crates/voxlet-format/src/grid/mod.rs)定义每个点。用部件、画格和坐标定位源数据，局部编号始终为 `y × 宽度 + x`，即使透明格也保有地址。编辑前可核对预期颜色。脱离原位置的点由独立部件和运动轨道驱动，写回场景后可以重开。上传时将连续 32 个位置视为一页，空页和未变化的页可共享。只有节省空间时才使用[稀疏页表](../crates/voxlet-gpu/src/upload/grid.rs)。稠密画格保持直接访问，索引动画沿用分页窗口。

[角色粒子](../crates/voxlet-gpu/src/effects/actor_particles/mod.rs)读取本帧已求解的关节和原有表面、体素、图层、网格缓冲。模拟器决定角色和时间，渲染器按可见姿态取样并在图形处理器上准备绘制。运行中的同名角色不能继承已删除实例的粒子。另一视角需要按该视角的姿态重新解析部件范围。

[特效时间线](../crates/voxlet-gpu/src/effects/timeline.rs)负责绑定、替换和回收轨道。[光场](../crates/voxlet-gpu/src/effects/post/)负责曝光、辉光和镜头光斑，[合成器](../crates/voxlet-gpu/src/composition/)处理图层、遮罩和透明混合。作品的镜头、颜色和节奏由应用提供。宿主可以直接调度结构化轨道，也可以按帧提交灯光图元。保存完整演出时需同时保存控制指令和对应场景，单独加载场景不会重建宿主的实时操作。

### 离线压缩与跨场景复用

`voxlet build scene.json --compact --out scene.vxc` 对每个数据块分别选择最小的无损存储方式。粒子细节层可以采用普通或高压缩的 LZ4（快速分块压缩），也可以采用[紧凑布局](../crates/voxlet-format/src/chunks/dense/mod.rs)。紧凑块在 v6 目录中设置 `flags = 1` 和 `codec = Raw`，内部按原样保留场景专属前缀，随后写入变换后的字节数和独立的 DEFLATE 压缩流。目录记录的展开长度和校验值始终对应原始规范数据。读取时限制中间数据的大小、验证完整性，再交给既有的分层读取和模拟逻辑。

- 粒子按坐标轴存差值，网格使用坐标表，常用步长可用短编号表示。颜色使用可逆的通道差值，法线沿用原有的精度。相邻双关节绑定只需起始关节和一个权重，其他绑定保留原编码。
- 稀疏形变按目标分列。全为正零的列只记标志。能完整还原每个浮点位的列才使用短整数，其他列保留原始位，负零也能恢复。
- 动作轨道对相邻采样值的二进制表示做二阶差分。解码后时刻、精确旋转、关键帧和缓动类型保持不变。实时编辑及普通 `build` 继续使用默认布局。旧播放器会拒绝带新标志的文件，需要交给旧播放器时，用当前工具运行 `voxlet build compact.vxc --out compatible.vxc`。

迁移已有文件用 `voxlet build input.vxc --compact --out output.vxc`。工具先用当前引擎验证场景，直接压缩原始数据块，避免按当前导出规则重新采样旧动作的旋转。已压缩的块、采用其他历史布局的粒子层和体积没有缩小的块沿用原始字节。对输出再次执行相同操作，文件保持不变。

加 `--compact --json` 时，命令行还会输出 `storage`，每项为 `[类型, 起始字节, 长度]`。粒子、形变和动作可单独存放。场景保留自己的目录、资产编号和关节映射。只有内容逐字节一致的区段才能共享，增加动作不会改写已有的粒子区段。

网页组件可直接打开单个 `.vxc`，也可读取 `.vxc.json` 清单。[加载器](../packages/web/src/bundle.ts)只从相邻的 `parts/` 获取以内容摘要命名的文件，按清单写入场景的指定位置，并校验完整文件的 SHA-256（内容摘要）。切换场景时已缓存的文件可复用。编辑、保存工程和引擎载入仍然接收完整场景字节，清单不参与播放时的关节求值。这项复用节省存储和下载量，解码后的粒子仍占用原有的内存。

## 兼容性约定

**Voxlet 1.2.0** 是兼容起点。命令行工具、开发包和原生库按同一个项目版本发布。[根清单](../package.json)决定发布版本，[Rust 工作区](../Cargo.toml)与各发布包必须与它一致。项目版本用于选择工具，源稿修订用于确定一次编辑的内容，两者分别管理。

同一主版本内，每个新发行版都必须保留从兼容起点到上一版的公开调用方式和既有文件的读取能力。

- [编译器](../crates/voxlet-compiler/src/entity.rs)继续接受原有的实体源稿与配方。新增可选字段缺省时保留旧行为。
- [播放器](../crates/voxlet-ffi/src/runtime/mod.rs)直接加载已有场景（`.vxc`），无需找回源稿重编。[编译器](../crates/voxlet-compiler/src/pack.rs)读取已有资产包（`.vxpack`）用于制作场景。扩展按实际使用的能力声明。例如只有用到图层蒙版的作品才要求播放器支持蒙版。旧播放器缺少必需能力时应明确拒绝加载。
- [Studio](../apps/studio/src/features/projects/archive.ts)继续打开已有工程，恢复角色初值、素材、分镜和随包保存的源稿。保留文件摘要、引用、读取预算和源稿校验。更新编译器时，带源稿的旧工程也要覆盖到，不能仅检查空白工程。
- [宿主协议](../packages/protocol/src/index.ts)保留旧指令、参数含义与回执。命令行和开发包的公开字段不能在次版本中删除或改义。

文件头和源稿内的标识由工具写入、读取器校验，不需要用户选择或手改。新增能力时保留旧样本，并补充覆盖新能力的样本。[兼容检查](../.github/workflows/ci.yml)用基线发行版生成场景、资产包和源稿，交给开发版读回。[Studio 归档用例](../apps/studio/tests/studio-projects.mjs)独立构造基线工程结构，检查角色初值、视差和源稿引用。确实需要中断兼容时，必须升主版本并先提供迁移步骤和可验证的转换路径。
