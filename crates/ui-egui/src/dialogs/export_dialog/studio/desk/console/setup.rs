use super::*;

pub(super) fn setup_provider(base: &str) -> usize {
    match base.trim().trim_end_matches('/') {
        ARK_PLAN => 8,
        QWEN_PLAN => 9,
        GROK | XAI => 4,
        url => [0,1,2,5,6,7].into_iter().find(|&i| Seat::preset(i).base == url).unwrap_or(3),
    }
}

pub(super) const SETUP: [(&str,&str);10] = [
    ("① 登录 OpenAI Platform，选择项目，在 API Keys 创建并复制密钥。\n② 确认项目已开通 API 计费及图像模型权限，保留默认地址。","① Select a project in OpenAI Platform and create a secret key under API Keys.\n② Check API billing and image access. Keep the preset URL."),
    ("① 登录火山方舟，选择北京地域和项目，在 API Key 管理创建密钥。\n② 确认已开通 Seedream，选按量付费，使用模型 ID 或接入点 ID。","① Create an API key in your Beijing project in Volcengine Ark.\n② Enable Seedream, select pay-as-you-go and use the model or endpoint ID."),
    ("① 登录阿里云百炼，选择华北 2（北京）及业务空间，在 API Key 页面创建密钥。\n② 确认有千问图像权限，选按量付费，保持北京接口地址。","① Create a Model Studio API key in the Beijing region and workspace.\n② Check Qwen Image access and keep the Beijing pay-as-you-go URL."),
    ("① 在服务商控制台创建密钥，复制其提供的接口地址和模型 ID。\n② 选择匹配的协议并填写地址。只向可信地址提交对应密钥。","① Get a key, base URL and model ID from your provider.\n② Match the protocol and enter the URL. Only send keys to trusted hosts."),
    ("① 登录 xAI Console，选择团队，在 API Keys 创建并复制密钥。\n② 确认团队有可用额度和图像权限，选择 Grok 图像模型。","① Select a team in xAI Console and create a key under API Keys.\n② Check team credits and permissions, then choose a Grok image model."),
    ("① 登录 Google AI Studio，在 API Keys 选择项目并复制或创建密钥。\n② 没有项目时先创建或导入，再确认项目已启用所选图像模型所需的计费。","① In Google AI Studio, select a project under API Keys and copy or create a key.\n② Create or import a project if needed. Check billing for the chosen image model."),
    ("① 注册 Black Forest Labs，验证邮箱后登录 Dashboard，在 API Keys 创建密钥。\n② 确认账户有可用点数，选择可用的 FLUX 模型并保留默认地址。","① Verify your email and create a key in the Black Forest Labs dashboard.\n② Check credits and select an available FLUX model. Keep the preset URL."),
    ("① 登录腾讯云 TokenHub，在 API Key 管理中新建密钥。\n② 允许访问所选混元图像模型，使用 TokenHub 密钥，勿填云账号 SecretId。","① Create a key under API Key Management in Tencent Cloud TokenHub.\n② Grant access to the Hunyuan image model. Use the TokenHub key, not a cloud SecretId."),
    ("① 在火山方舟开通 Agent Plan，从套餐页面复制专属密钥。\n② 选择火山引擎 Agent Plan 和套餐支持的 Seedream 模型，勿混用按量密钥。","① Activate Agent Plan in Volcengine Ark and copy its dedicated key.\n② Select Agent Plan and a supported Seedream model. Avoid pay-as-you-go keys."),
    ("① 在百炼开通 Token Plan。个人版从「我的订阅」复制专属密钥，团队版先分配席位。\n② 选择阿里云百炼 Token Plan，核对套餐支持的图像模型，勿混用按量密钥。","① Activate Token Plan in Alibaba Cloud Model Studio and create a dedicated plan key.\n② Select Token Plan and a supported image model. Avoid pay-as-you-go keys."),
];

#[test]
fn guides_follow_endpoint_even_for_custom_accounts() {
    for i in 0..8 {assert_eq!(setup_provider(&Seat::preset(i).base),i);}
    assert_eq!(setup_provider(ARK_PLAN),8);
    assert_eq!(setup_provider(QWEN_PLAN),9);
    assert_eq!(setup_provider("https://example.com"),3);
}
