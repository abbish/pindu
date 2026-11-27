import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { insideRoots, skillRoots } from "./skillRead.ts";

test("read 只能读 skill 目录里的文件", (t) => {
  const base = mkdtempSync(join(tmpdir(), "skill-read-"));
  const skill = join(base, "skills", "tutor-vocabulary");
  mkdirSync(skill, { recursive: true });
  writeFileSync(join(skill, "SKILL.md"), "x");
  writeFileSync(join(base, "secret.txt"), "x");
  // Windows 未开开发者模式时普通用户不能建符号链接（EPERM）：只跳过符号链接这一条，其余照测
  let linked = true;
  try {
    symlinkSync(join(base, "secret.txt"), join(skill, "link.md"));
  } catch (e) {
    if (process.platform !== "win32" || (e as NodeJS.ErrnoException).code !== "EPERM") throw e;
    linked = false;
    t.diagnostic("Windows 没有创建符号链接的权限，跳过符号链接用例（开启开发者模式后会测）");
  }
  const roots = skillRoots(skill);

  assert.ok(insideRoots(join(skill, "SKILL.md"), "/", roots));
  assert.ok(insideRoots("SKILL.md", skill, roots), "相对路径按工作目录解析");
  assert.ok(!insideRoots(join(skill, "..", "..", "secret.txt"), "/", roots), "不能用 .. 跳出");
  if (linked) assert.ok(!insideRoots(join(skill, "link.md"), "/", roots), "不能用符号链接跳出");
  assert.ok(!insideRoots(join(base, "secret.txt"), "/", roots));
  assert.ok(!insideRoots("", "/", roots));
});
