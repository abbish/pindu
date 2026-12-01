// 把一个已发布的 GitHub Release 的更新包同步到阿里云 OSS 香港的镜像（国内连 GitHub 常常很慢或连不上）。
//
// 用法：node scripts/mirror-release.mjs <附件目录> <标签，如 v0.7.3> [--latest] [--dry-run]
//   附件目录：`gh release download <标签>` 下载下来的文件，至少要有 latest.json 和它引用的更新包
//   --latest：同时把镜像的 latest.json 换成这个版本（只有它是 GitHub 上的「最新发布」时才该加，见 mirror.yml）
//   --dry-run：只打印要上传什么，不连 OSS
// 环境变量：ALIYUN_OSS_ACCESS_KEY_ID / ALIYUN_OSS_ACCESS_KEY_SECRET / ALIYUN_OSS_BUCKET / ALIYUN_OSS_ENDPOINT（如 oss-cn-hongkong.aliyuncs.com）
//
// 镜像结构与 GitHub 一一对应：<桶>/latest.json、<桶>/<标签>/<文件名>（= releases/download/<标签>/<文件名>）。
// 应用从镜像下载失败时按这个对应关系改从 GitHub 下载（src-tauri/src/handlers/updater.rs `github_fallback`），改结构要两边一起改。
// 先传更新包、最后传 latest.json，并从公网读回来核对：应用看到新的 latest.json 时，包一定已经在了。
import { existsSync, readFileSync, statSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';

const GITHUB_DOWNLOAD = 'https://github.com/abbish/pindu/releases/download/';

const args = process.argv.slice(2);
const [assetsDir, tag] = args.filter((a) => !a.startsWith('--'));
const promote = args.includes('--latest');
const dryRun = args.includes('--dry-run');
if (!assetsDir || !/^v\d+\.\d+\.\d+/.test(tag ?? '')) {
  console.error('用法：node scripts/mirror-release.mjs <附件目录> <标签> [--latest] [--dry-run]');
  process.exit(2);
}

const env = (name) => {
  const value = process.env[name]?.trim();
  if (!value && !dryRun) throw new Error(`缺少环境变量 ${name}`);
  return value ?? '';
};
const bucket = env('ALIYUN_OSS_BUCKET') || 'pindu-update-center';
const endpoint = env('ALIYUN_OSS_ENDPOINT') || 'oss-cn-hongkong.aliyuncs.com';
const mirrorBase = `https://${bucket}.${endpoint}/`;

// 镜像用的 latest.json：只把下载地址从 GitHub 换成镜像，其它（版本、说明、签名）原样保留
const manifest = JSON.parse(readFileSync(join(assetsDir, 'latest.json'), 'utf8'));
if (`v${manifest.version}` !== tag) throw new Error(`latest.json 的版本 ${manifest.version} 和标签 ${tag} 不一致`);
const files = new Set();
for (const [platform, entry] of Object.entries(manifest.platforms ?? {})) {
  const prefix = `${GITHUB_DOWNLOAD}${tag}/`;
  if (!entry.url?.startsWith(prefix)) throw new Error(`${platform} 的下载地址不是这个版本的 GitHub 附件：${entry.url}`);
  const name = entry.url.slice(prefix.length);
  if (!existsSync(join(assetsDir, name))) throw new Error(`缺少 ${platform} 的更新包 ${name}`);
  files.add(name);
  entry.url = `${mirrorBase}${tag}/${name}`;
}
if (files.size === 0) throw new Error('latest.json 里没有任何平台');
const mirrorManifest = JSON.stringify(manifest, null, 2) + '\n';

console.log(`镜像 ${mirrorBase}`);
for (const name of files) console.log(`  ${tag}/${name}`);
if (promote) console.log('  latest.json');
if (dryRun) {
  console.log('--dry-run：不上传。镜像用的 latest.json：');
  console.log(mirrorManifest);
  process.exit(0);
}

// ali-oss 由工作流临时装在 OSS_SDK_DIR（不进项目依赖）
const require = createRequire(join(process.env.OSS_SDK_DIR ?? process.cwd(), 'package.json'));
const OSS = require('ali-oss');
const client = new OSS({
  region: endpoint.split('.')[0],
  bucket,
  accessKeyId: env('ALIYUN_OSS_ACCESS_KEY_ID'),
  accessKeySecret: env('ALIYUN_OSS_ACCESS_KEY_SECRET'),
  secure: true,
  timeout: 10 * 60 * 1000,
});

for (const name of files) {
  const started = Date.now();
  await client.put(`${tag}/${name}`, join(assetsDir, name));
  console.log(`已上传 ${tag}/${name}（${Math.round((Date.now() - started) / 1000)}s）`);
}

/** 从公网读回来：确认桶是公共读、文件完整（更新包只比大小，省得把几百 MB 再下一遍） */
async function verify(key, expected) {
  const res = await fetch(`${mirrorBase}${key}`, { method: Buffer.isBuffer(expected) ? 'GET' : 'HEAD', cache: 'no-store' });
  if (!res.ok) throw new Error(`公网读不到 ${key}：HTTP ${res.status}（存储桶要设为公共读）`);
  const same = Buffer.isBuffer(expected)
    ? Buffer.from(await res.arrayBuffer()).equals(expected)
    : Number(res.headers.get('content-length')) === expected;
  if (!same) throw new Error(`公网读到的 ${key} 和上传的不一样`);
}
for (const name of files) await verify(`${tag}/${name}`, statSync(join(assetsDir, name)).size);

if (promote) {
  await client.put('latest.json', Buffer.from(mirrorManifest), {
    headers: { 'Content-Type': 'application/json', 'Cache-Control': 'no-cache' },
  });
  await verify('latest.json', Buffer.from(mirrorManifest));
  console.log(`已把镜像的 latest.json 换成 ${tag}`);
} else {
  console.log('这个版本不是 GitHub 上的最新发布，没有改镜像的 latest.json');
}
