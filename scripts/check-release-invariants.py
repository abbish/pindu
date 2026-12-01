#!/usr/bin/env python3
"""发行不变量：保证用户覆盖安装新版本后，数据还在、能顺利升级。

1. 应用标识（tauri.conf.json identifier）不变 —— 数据目录按它定位，改了就会在新位置建空库；
2. 数据库文件名（app_paths.rs DB_FILE）不变；
3. 迁移文件命名规范、编号从 001 连续；
4. 已发布的迁移内容不变：src-tauri/migrations.lock 记录每个迁移的 sha256，只允许追加新迁移。
   用户的库里记着每个已执行迁移的校验和，改动已发布的迁移会让升级被拒绝（见 startup.rs）；
5. 应用内更新的公钥与地址不变：改了已安装的应用就再也收不到更新（换钥匙的流程见 docs/RELEASING.md，届时同步改这里）；
6. 正式版的内容安全策略不拦运行时插入的样式：轻提示（sonner）、对话框的滚动锁定等会往页面插 <style>。Tauri 打包时默认往
   style-src 加 nonce / 哈希，一旦有它们浏览器就忽略 'unsafe-inline'，这些样式被拦掉——提示变成页面底部没有样式的一行字
   或完全看不见；开发版不套这套策略，平时测不出来。所以 style-src 允许内联时，必须关掉 Tauri 对 style-src 的改写。

用法：
  python3 scripts/check-release-invariants.py           # 检查
  python3 scripts/check-release-invariants.py --update  # 把新增的迁移追加进锁文件（不会改已有条目）
"""
import hashlib
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
IDENTIFIER = "com.redlark.pindu-app"
DB_FILE = "vocabulary.db"
MIGRATIONS = ROOT / "src-tauri" / "migrations"
LOCK = ROOT / "src-tauri" / "migrations.lock"
UPDATER_PUBKEY = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDhEMUU2MzJEMjRDRTM4M0IKUldRN09NNGtMV01lamJGK2RQZ21KNWVMWlpWSVk4Njh6bXhIcUUySEJ4MUl4Ly9NRCtnTFkrSWwK"
# 镜像在前（国内连 GitHub 常常很慢，镜像由 .github/workflows/mirror.yml 同步），GitHub 兜底；
# 已发布的旧版本只认 GitHub 那一个地址，所以 GitHub 的地址永远不能去掉
UPDATER_ENDPOINTS = [
    "https://pindu-update-center.oss-cn-hongkong.aliyuncs.com/latest.json",
    "https://github.com/abbish/pindu/releases/latest/download/latest.json",
]
NAME = re.compile(r"^(\d{3})_[a-z0-9_]+\.sql$")


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main() -> int:
    update = "--update" in sys.argv[1:]
    errors: list[str] = []

    conf = json.loads((ROOT / "src-tauri" / "tauri.conf.json").read_text(encoding="utf-8"))
    if conf.get("identifier") != IDENTIFIER:
        errors.append(f"tauri.conf.json identifier 必须是 {IDENTIFIER}（现在是 {conf.get('identifier')}）：改了用户会找不到原来的数据")

    updater = conf.get("plugins", {}).get("updater", {})
    if updater.get("pubkey") != UPDATER_PUBKEY:
        errors.append("tauri.conf.json plugins.updater.pubkey 被改了：已安装的应用会无法验证新的更新（换钥匙见 docs/RELEASING.md）")
    if updater.get("endpoints") != UPDATER_ENDPOINTS:
        errors.append(f"tauri.conf.json plugins.updater.endpoints 必须是 {UPDATER_ENDPOINTS}：改了已安装的应用会找不到更新")
    security = conf.get("app", {}).get("security", {})
    style_src = (security.get("csp") or {}).get("style-src", "") if isinstance(security.get("csp"), dict) else ""
    disabled = security.get("dangerousDisableAssetCspModification", False)
    if security.get("csp") and "'unsafe-inline'" not in style_src:
        errors.append("tauri.conf.json app.security.csp 的 style-src 要允许 'unsafe-inline'：轻提示与对话框会在运行时插入样式")
    if security.get("csp") and not (disabled is True or (isinstance(disabled, list) and "style-src" in disabled)):
        errors.append("tauri.conf.json app.security.dangerousDisableAssetCspModification 要包含 \"style-src\"：否则正式版里 Tauri 往 style-src 加 nonce，'unsafe-inline' 失效，提示等运行时样式被拦（开发版看不出来）")
    connect_src = (security.get("csp") or {}).get("connect-src", "") if isinstance(security.get("csp"), dict) else ""
    if security.get("csp") and "blob:" not in connect_src.split():
        errors.append("tauri.conf.json app.security.csp 的 connect-src 要包含 blob:：跟读评估与语音输入用 fetch 读录音（blob: 地址），正式版不允许时全部失败（开发版看不出来）")
    mac_conf = json.loads((ROOT / "src-tauri" / "tauri.macos.conf.json").read_text(encoding="utf-8"))
    entitlements = mac_conf.get("bundle", {}).get("macOS", {}).get("entitlements")
    plist = (ROOT / "src-tauri" / entitlements).read_text(encoding="utf-8") if entitlements and (ROOT / "src-tauri" / entitlements).exists() else ""
    for key, why in (
        ("com.apple.security.cs.disable-library-validation", "正式包开着 hardened runtime，没有它随包的 ONNX Runtime 加载不了（发音评估、语音输入不可用；开发版看不出来）"),
        ("com.apple.security.device.audio-input", "hardened runtime 下没有它拿不到麦克风"),
    ):
        if key not in plist:
            errors.append(f"tauri.macos.conf.json bundle.macOS.entitlements 指向的文件要包含 {key}：{why}")
    if conf.get("bundle", {}).get("createUpdaterArtifacts") is not False:
        errors.append("tauri.conf.json bundle.createUpdaterArtifacts 应为 false（发版时由 package.mjs 在有私钥时打开），否则没有私钥的本地打包会失败")

    paths_rs = (ROOT / "src-tauri" / "src" / "app_paths.rs").read_text(encoding="utf-8")
    if f'pub const DB_FILE: &str = "{DB_FILE}";' not in paths_rs:
        errors.append(f"app_paths.rs 的 DB_FILE 必须是 {DB_FILE}：改了用户会找不到原来的数据")

    files = sorted(p for p in MIGRATIONS.iterdir() if p.suffix == ".sql")
    for i, path in enumerate(files, start=1):
        m = NAME.match(path.name)
        if not m:
            errors.append(f"迁移文件名不规范：{path.name}（应为 NNN_小写下划线描述.sql）")
        elif int(m.group(1)) != i:
            errors.append(f"迁移编号不连续：第 {i} 个文件是 {path.name}")

    locked: dict[str, str] = {}
    if LOCK.exists():
        for line in LOCK.read_text(encoding="utf-8").splitlines():
            if line.strip() and not line.startswith("#"):
                digest, name = line.split(maxsplit=1)
                locked[name] = digest
    present = {p.name: p for p in files}
    for name, digest in locked.items():
        if name not in present:
            errors.append(f"已发布的迁移被删除或改名：{name}")
        elif sha256(present[name]) != digest:
            errors.append(f"已发布的迁移被修改：{name}（只能新增迁移，不能改已有的）")
    new = [p for p in files if p.name not in locked]

    if new and update and not errors:
        header = "" if LOCK.exists() else (
            "# 已发布迁移的 sha256（scripts/check-release-invariants.py 守护）：只能追加，不能修改或删除。\n"
            "# 新增迁移后运行 python3 scripts/check-release-invariants.py --update\n"
        )
        with LOCK.open("a", encoding="utf-8") as f:
            f.write(header + "".join(f"{sha256(p)}  {p.name}\n" for p in new))
        print(f"已把 {len(new)} 个新迁移追加进 {LOCK.relative_to(ROOT)}")
        new = []
    for p in new:
        errors.append(f"新迁移还没登记：{p.name}（运行 python3 scripts/check-release-invariants.py --update）")

    if errors:
        print("发行不变量检查失败：")
        for e in errors:
            print(f"  - {e}")
        return 1
    print(f"发行不变量 OK：identifier={IDENTIFIER}，数据库 {DB_FILE}，更新公钥与地址未变，{len(files)} 个迁移均已登记且未改动")
    return 0


if __name__ == "__main__":
    sys.exit(main())
