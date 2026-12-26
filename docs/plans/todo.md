# 资产与动作系统实施清单

按[实施方案](./plan.md)执行。**P0（第一批 A–F）已完成 19/19 项实现及[开发环境验收](./p0-acceptance.md)。** 每组的验收点保留为后续验证和回退依据。G–K 仍为后续工作。

[使用示例](../AUTHORING.md#independent-motion-keys)覆盖从插键到会话保存。主要新增文件包括[独立轨道](../../crates/voxlet-compiler/src/entity/tracks.rs)、[插改删操作](../../crates/voxlet-compiler/src/entity/tracks/edit.rs)、[采样时间](../../crates/voxlet-authoring/src/playback/sampling.rs)、[姿态查询](../../crates/voxlet-ffi/src/runtime/pose.rs)、[工作台检视](../../apps/studio/src/features/timeline/useActorInspection.ts)和[姿态面板](../../apps/studio/src/features/timeline/ActorPosePanel.tsx)。

下文的编译器、创作、模拟、格式、渲染、跨端分别指 `crates/voxlet-{compiler,authoring,sim,format,gpu,ffi}/src/` 下对应目录。协议指 `packages/protocol/src/`，工作台指 `apps/studio/src/`。测试文件相对所属模块的根目录。未实施项中标为“新增”的文件名是建议位置。

## 时间与观测

### A 让三维角色按毫秒定位

- [x] **A1 小，无前置**。在模拟 `skeleton.rs`、`lib.rs` 提取唯一的采样时间结果。对 1200 毫秒的单次、循环和往返动作，输入 1200 毫秒分别得到 1200、0、1200，往返到 1300 时得到 1100。另测离散采样频率。
- [x] **A2 中，依赖 A1**。在模拟 `packet.rs`、`lib.rs`、协议 `index.ts` 加入按角色与毫秒定位的命令和可选时间字段。旧按帧请求继续可用。未知角色返回明确结果，暂停拖动不推进其他角色。
- [x] **A3 中，依赖 A2**。在跨端 `runtime/mod.rs`、`targets/wasm.rs`、网页 `packages/web/src/VoxletStage.tsx` 传递请求与实际动作、采样时间和过渡进度。旧调用方可忽略新字段，切换角色后不会复用此前的返回值。

**A 验收** — 交换首轨与次轨、去掉首轨全部键、播放只有静态几何的动作。进度和定位结果保持一致。旧的按图像帧定位仍能精确切图。

### B 分开静态统计与动态姿态

- [x] **B1 中，依赖 A1**。在模拟 `observation.rs`、`lib.rs`、跨端 `runtime/particles.rs` 读取本次已求得的姿态。取挂点和部分点的世界坐标，同一采样连续查询两次返回一致且不重复产生事件。
- [x] **B2 中，依赖 B1、A3**。在跨端 `runtime/mod.rs`、`runtime/particles.rs`、`targets/wasm.rs`、`runtime/tests.rs` 增加按角色查询。混合卡片与多表面的场景可以准确选取，换包、跳转、换角色后无错误的前帧差值。
- [x] **B3 中，依赖 B2**。在网页 `VoxletStage.tsx`、工作台 `App.tsx`、`features/viewport/StageViewport.tsx`、`features/timeline/TimelineDock.tsx` 更新选中对象与展示。三维显示毫秒和姿态，二维继续显示图像帧，缺失数据有原因，迟到的结果不能覆盖新选择。

**B 验收** — 用方案第 3 节双角色方法交换时间，检查局部姿态交换、静态点数不变。分别检查暂停、过渡、同一帧号重载不同资产、无上次样本和工作台导出。关闭详情时不做全量点遍历。

## 独立关键帧

### C 建立兼容的源文档

- [x] **C1 小，无前置**。用编译器 `tests/source_blocks.rs`、创作 `tests/repository.rs` 固定旧源、小文档和分块文档的读取结果、版本标识与历史恢复。保留第 1 版路径清单样例。
- [x] **C2 中，依赖 C1**。在编译器 `entity.rs`、`entity/document.rs`、`entity/source.rs`、`entity/product.rs` 统一新旧版本分派和构建报告。旧文档无新增空字段，内外版本不符、未知版本或坏块均拒绝。新能力未接通前不开放公共写入。
- [x] **C3 中，依赖 C2**。在编译器 `entity/document.rs`、`entity/tracks.rs`、`entity.rs` 和 `tests/author_tracks.rs` 实现独立角度轨道的校验、求值与无损转换。覆盖整圈、端点、锁、限位、重复键、目标冲突、键预算和归一化时间精度冲突。

**C 验收** — 读取旧示例不改变版本标识。仅转换右前臂后逐一比对 13 个节拍和每段中点。任一非法输入均在产生可确认候选前报出动作、部件和时间。

### D 插键并生成可播放结果

- [x] **D1 中，依赖 C3**。在编译器 `entity/edit.rs`、`entity/tracks/edit.rs`、`tests/author_tracks.rs` 增加插入、更新、删除。首次编辑只转换目标数组。循环端点联动，旧操作遇已转换轨道明确拒绝覆盖。
- [x] **D2 中，依赖 C3**。在编译器 `pipelines/surface/rig.rs`、`pipelines/sprite/parts.rs`、`tests/author_tracks.rs`、`tests/author_pixels.rs` 接入独立轨道。按第 5 版场景解码，右前臂 250 毫秒约 24°，原节拍各层像素、源图位置、上臂键数及表面点一致。
- [x] **D3 中，依赖 D1、D2**。在编译器 `entity/product.rs`、`entity/product/incremental.rs`、创作 `tests/session.rs` 限定依赖与失效范围。对照纯动作、改父轴、改点集合和动作混合编辑。增量与完整构建结果等价，无法证明复用安全时回退完整编译。

**D 验收** — 对示例执行插入、更新和删除，逐次比较解码后的姿态与二维帧映射。纯动作编辑不重复采样静态几何。确认路径仍允许独立完整重编译。保留原有图像保持键前、键时和键后三组结果。

### E 接入检查、确认与恢复

- [x] **E1 中，依赖 D1、D2**。在创作 `query.rs`、`playback.rs`、`playback/motion.rs`、`guard/readiness.rs` 统一查询时间和驱动关节集合。报告区分节拍、源键与额外采样，仍覆盖子部件继承运动、末端和循环接缝。
- [x] **E2 中，依赖 E1**。在创作 `guard/mod.rs`、`guard/evaluate.rs`、`guard/repair.rs`、`tests/goals.rs`、`tests/repair.rs` 增加编辑影响与覆盖判定。构造只在 250 毫秒违反规则的样例，要求能检出，修复指向真实键或显式插入请求。原第 3 拍的规则仍在 300 毫秒执行。
- [x] **E3 中，依赖 D3、E2**。在创作 `repository/transaction.rs`、`portable/session.rs`、`tests/repository.rs`、`tests/session.rs` 处理新版候选。试改、失败、重启和重复请求不污染活动版本。确认重新计算，过期版本、坏产物和缺少必要审批都不能通过。

**E 验收** — 以旧版项目试改一次后放弃，再试改并确认，重开后恢复原版。核对源标识、检查结论、历史、旧场景固定引用和未确认候选。原生项目和可移植会话采用相同的操作语义。

### F 开放编辑入口和三维变换

- [x] **F1 中，依赖 E3**。在命令行 `crates/voxlet-cli/src/commands/` 下的 `entity.rs`、`entity/operations.rs`、`schema/authoring.rs` 以及协议 `authoring.ts`、`tools.ts` 同步版本、操作、错误与能力声明。命令行与工具调用接受同一请求，未知操作不会被降级成旧写入。
- [x] **F2 中，依赖 F1**。在协议 `authoringSession.ts`、`index.ts`、`packages/web/src/authoring.ts`、`packages/react-native/src/compiler.ts`、`docs/AUTHORING.md` 接入按时间编辑及持久化示例。接入方能判定读写能力，同一候选在两端重开后结果一致。

**F2 验收** — 从命令行和可移植会话分别插入同一个前臂关键帧，确认右前臂 14 键、上臂 13 键、原检查仍通过，重开后两边版本标识一致。

- [x] **F3 中，依赖 D2、E2**。在编译器 `entity/tracks.rs`、`entity/document.rs`、`pipelines/surface/rig.rs`、`tests/author_tracks.rs` 增加限定三维表现的局部位移、旋转和缩放。验证非原点父关节、不同尺寸、非法四元数、非正缩放与单轴限制。先限定内部调用。
- [x] **F4 中，依赖 F2、F3、B3**。在创作 `guard/evaluate.rs`、`playback/motion.rs`、协议 `authoring.ts`、命令行 `commands/schema/authoring.rs`、创作 `tests/playback.rs` 补齐三维变换能力声明与检查。验证过渡、挂点、姿态预览和逆向运动学后的观测，明确二维表现没有被改动。

**F 验收** — 先交付 F1–F2 的单轴链路，再开放 F3–F4。用第 1 节操作从外部请求走完编辑、保存、播放、检查和回退。旧宿主仍可以播放兼容场景。工作台先支持查看定位，完整曲线编辑器不列入本批次。

## 动作复用与导入

### G 保存动作并适配目标角色

- [ ] **G1 中，依赖 F2**。扩展创作 `query/action.rs`、`query/action/poses.rs`、`tests/actions.rs`。写出带版本的动作模板，保留稀疏时间、命名姿势和接触意图。读取旧模板不丢语义，模板内无目标点下标。
- [ ] **G2 中，依赖 G1**。在创作 `query/action.rs`、新增 `query/action/mapping.rs`、`tests/actions.rs`、`tests/poses.rs` 实现映射预览。覆盖改名、相反轴、父链冲突、重复候选、比例变化和缺少姿势。非支持通道明确列出。
- [ ] **G3 中，依赖 G2、E3**。在创作 `repository/transaction.rs`、`portable/session.rs`、编译器 `entity/document.rs`、命令行 `commands/entity/operations.rs` 和 `examples/authoring/inspector/transfer.mjs` 保存来源版本和已展开的目标轨道。升级模板时产生差异候选，保留目标的局部编辑。

**G 验收** — 将改名的挥手动作应用到另一角色，复查两次接触与目标关节限位。断开模板后能重开播放。改动模板后原场景保持不变。目标匹配歧义时不能确认。

### H 修复快速动作采样，保留可编辑来源

- [ ] **H1 中，可与 C 并行**。在编译器 `pipelines/mesh/anim.rs`、`pipelines/mesh/types.rs`、`tests/retarget_3d_anim.rs` 建立源求值基准和分骨骼时间选择。构造 32 个以上时间、短抬手、跳变、循环接缝和长父子链，先记录现有误差再固定允许误差和预算。
- [ ] **H2 中，依赖 H1**。在编译器 `pipelines/mesh/anim.rs`、`pipelines/mesh/retarget.rs`、`pipelines/mesh/surfel/sample.rs`、`pipelines/mesh/showroom.rs`、`tests/retarget_3d_anim.rs` 接入按误差补键和导入报告。对现有隐藏关节的零缩放保留播放行为，独立检查保持键的边界。超过预算时显式返回错误或列明不可满足的精度。

**H2 验收** — 比较原始时间与段内探针的角度和末端位置，包含 247–253 毫秒的短动作。重定向和表面导入在同一误差约定下分别验收。

- [ ] **H3 中，依赖 H2、F4**。在编译器 `pipelines/mesh/glb.rs`、`pipelines/mesh/surfel/sample.rs`、`pipelines/mesh/types.rs`、`pipelines/mesh/showroom.rs` 保存可选采样来源和绑定。检查重排后的点能回到原三角形，重复导入可识别拓扑变化。
- [ ] **H4 中，依赖 H3**。在编译器 `entity/source.rs`、`pipelines/surface/mod.rs`、新增 `pipelines/mesh/authoring.rs`、命令行 `commands/bake_mesh.rs` 和编译器 `tests/author_surface.rs` 接通可表达的导入子集。改一处关节重开后保持一致。其余模型仍能走旧播放导入并返回不可编辑的原因。

**H 验收** — H1–H2 独立交付。H3–H4 再比对可编辑源重编译后的绑定、静止姿态和运动结果。多权重不能无声降为刚性。

## 局部形变与外观

### I 先证明少量点的形变可以重建

- [ ] **I1 中，依赖 F4**。在编译器 `pipelines/surface/mod.rs`、新增 `pipelines/surface/shapes.rs`、`entity/tracks.rs`、`tests/author_surface.rs` 用显式命名点实现一个眨眼样例。点重排不改变目标，缺点、重名或基准不匹配时拒绝。
- [ ] **I2 中，依赖 I1**。在格式 `lib.rs`、`surfel.rs`、新增 `v6/mod.rs`、`pack.rs` 和新增 `v6/tests.rs` 增加版本化读写与限额。检查损坏索引、重复偏移和超预算输入，旧版样例字节保持不变。
- [ ] **I3 中，依赖 I2**。在编译器 `pipelines/surface/rig.rs`、模拟 `skeleton.rs`、`observation.rs`、创作 `scene/measure/particles.rs`、`query/region.rs` 统一先形变后蒙皮的求值。权重为零回到静止形状，两个非零目标组合后查询能命中正确位置。

**I 验收** — 以同一批源点在权重 0、0.5、1 和两个形状叠加时比较手算结果、解码坐标及射线命中。暂不开启公众导出。导入模型要支持这条路径时另依赖 H4。

### J 渲染和发布新能力

- [ ] **J1 中，依赖 I3**。在渲染 `surfel_rt.rs`、`surfel_rt/sampling.rs`、`shaders/surfel.wgsl`、`shaders/surfel_pretransformed.wgsl`、`pipelines.rs` 接入按实例权重和各级点映射。检查直接与预变换绘制一致，包含包围盒外扩和没有形变的旧资产路径。
- [ ] **J2 中，依赖 J1**。在渲染 `morph.rs`、创作 `guard/evaluate.rs`、跨端 `runtime/particles.rs`、协议 `index.ts`、`scripts/authoring/coverage.mjs` 比较当前姿态、转场起点和跨端能力。多角色独立眨眼，低细节不会串点。仅在目标端支持时开放新格式。
- [ ] **J3 中，可在 J2 后单独排期**。在编译器 `entity/tracks.rs`、格式 `v6/mod.rs`、模拟 `skeleton.rs`、创作 `scene/measure/particles.rs`、渲染 `surfel_rt.rs` 增加部件显隐及已定义材质的离散切换。逐项检查部件、子级、挂点、拾取和接触。未贯通的表现继续禁用相应能力。

**J 验收** — 比较直接绘制与预变换的输出、跨版本读写、过渡、遮挡和资源开销。旧端打开新特性文件明确失败。未使用形变的包保持旧版本，旧资产无额外逐点缓冲区。

## 历史存储

### K 先测量，再决定是否共享编译块

- [ ] **K1 小，可与 A 并行**。扩展 `scripts/authoring/profile.mjs` 和 `docs/AUTHORING_CAPACITY.md`，用同一批输入记录 1、10、100 次纯动作编辑以及改几何对照，按方案第 7 节分项报告。测量后决定是否值得继续，注明比较基线与判定依据。
- [ ] **K2 中，依赖 K1 的收益结论、D3**。在编译器 `entity/product.rs`、格式 `v5/directory.rs`、创作 `repository/files.rs`、新增 `repository/blocks.rs`、`repository/mod.rs` 增加可选不可变块清单。保留原目录读取。先写块再发布清单，完全相同的几何块只写一次。
- [ ] **K3 中，依赖 K2**。在创作 `repository/transaction.rs`、`repository/evidence.rs`、`scene/archive.rs`、`tests/repository.rs`、`tests/session.rs` 覆盖缺块、损坏、发布中断、重试和旧目录恢复。导出后移走项目块目录，在独立位置复原并逐字节核对原文件。

**K 验收** — 公布整体存储净变化、确认耗时分布、失败与重试情况。逐版本比对源、场景、资产包、映射和检查结果。如收益不成立，保留基线报告与原布局。首版不清理历史数据。

## 验证范围

本轮已完成 A–F 的开发构建、全工作区测试、跨端会话对照和工作台实测。以下保留复测入口及 G–K 的后续验证安排。

| 范围 | 建议验证 |
| --- | --- |
| A–B | `cargo test -p voxlet-sim`、`cargo test -p voxlet-ffi`、双角色工作台定位和二维逐帧检查 |
| C–F | `cargo test -p voxlet-compiler --test author_tracks --test author_joint --test author_pixels --test author_surface --test source_blocks`、`cargo test -p voxlet-authoring`、`cargo test -p voxlet-cli`、新旧文档往返、网页及移动端会话导出重开 |
| G–H | `cargo test -p voxlet-compiler --test retarget_3d_anim`、既有动作迁移示例与新增短动作夹具 |
| I–J | `cargo test -p voxlet-format`、渲染路径对照、`voxlet check` 和 `voxlet render-qa` 输出人工审阅 |
| K | 容量脚本对照、故障恢复与独立导出 |
| 发布前 | 经授权后执行 `pnpm run check`，按目标端做开发构建并复核对应验收点。测试成功与视觉审批分别记录 |
