# cs-runtime

CounterStrike 产品权威状态：

- 使用 `sparkle-runtime` 的 60 Hz 固定步 `Runtime` 与 8 步子步上限；
- 相机、抓取、退出和逻辑步计数是 `World` 中的 `CsState` 资源；
- `InputSnapshot` 在 Input 相位交付，`cs.authority` 系统在 Systems 相位推进；
- 退出通过 `RuntimeCommand::Exit` 在 CommandCommit 生效；
- 提供 120 步确定性、600 步跨 30/60/144 Hz 一致性、零步帧、重复快照和退出重开测试。

桌面宿主与无头驱动必须共用此运行时，不另建循环或时钟。