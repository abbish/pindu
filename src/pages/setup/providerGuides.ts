import type { ProviderPresetKey } from '@/types/setup';

/**
 * 设置向导推荐的国内 AI 服务商与取密钥的文字指引（唯一 owner；与 src-tauri/src/services/provider_presets.rs 的 key 对应）。
 * 官网改版时只改这里。地址核对于 2026-11-30：Kimi 控制台已迁到 platform.kimi.com，MiniMax 已迁到 platform.minimax.cn。
 */
export interface ProviderGuide {
  key: ProviderPresetKey;
  name: string;
  /** 卡片上的一句话 */
  hint: string;
  /** 「打开官网」打开的页面（取密钥的地方；没登录时官网会先让人登录） */
  url: string;
  /** 文字步骤；按钮名照官网原文 */
  steps: string[];
  /** 容易拿错的密钥 */
  caution?: string;
}

export const PROVIDER_GUIDES: ProviderGuide[] = [
  {
    key: 'deepseek',
    name: 'DeepSeek',
    hint: '便宜，日常够用',
    url: 'https://platform.deepseek.com/api_keys',
    steps: ['用手机号注册并登录', '在「充值」里先充一点', '在「API keys」里点「创建 API key」', '复制那一串字，回到这里粘贴'],
  },
  {
    key: 'kimi',
    name: 'Kimi',
    hint: '读图片、读 PDF 稳',
    url: 'https://platform.kimi.com/console/api-keys',
    steps: ['用手机号注册并登录 Kimi 开放平台', '在「充值」里先充一点', '在「API Key 管理」里新建一个', '复制那一串字，回到这里粘贴'],
    caution: 'Kimi 会员、Kimi Code 的密钥不能用',
  },
  {
    key: 'zhipu',
    name: '智谱 GLM',
    hint: '国产老牌，模型多',
    url: 'https://bigmodel.cn/usercenter/proj-mgmt/apikeys',
    steps: ['用手机号注册并登录', '按页面提示完成实名认证，再充一点', '在「API Key」里添加一个新的', '复制那一串字，回到这里粘贴'],
    caution: 'GLM Coding Plan 的密钥不能用',
  },
  {
    key: 'minimax',
    name: 'MiniMax',
    hint: '新模型多、速度快',
    url: 'https://platform.minimax.cn/console/keys',
    steps: ['用手机号注册并登录', '在「余额」里先充一点', '在「接口密钥」里创建一个', '复制那一串字，回到这里粘贴'],
    caution: 'Token Plan 的密钥不能用',
  },
];
