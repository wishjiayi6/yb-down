use serde::{Deserialize, Serialize};

/// 用于表示 `BiliAuthStatus` 的数据结构。
///
/// 表示B站登录认证状态，包含是否已登录、登录来源（cookies/二维码/短信）、
/// 用户信息（用户名、头像、UID）以及验证等级等。
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct BiliAuthStatus {
    /// 是否已登录
    pub(in crate::app) logged_in: bool,
    /// 登录凭据来源（如 "cookies", "qrcode", "sms"）
    pub(in crate::app) source: String,
    /// B站用户名
    pub(in crate::app) username: Option<String>,
    /// 用户头像URL
    pub(in crate::app) avatar: Option<String>,
    /// B站用户UID
    pub(in crate::app) mid: Option<u64>,
    /// 提示消息
    pub(in crate::app) message: Option<String>,
    /// 账号验证等级
    pub(in crate::app) verification_level: Option<String>,
    /// 账号是否已完成实名认证
    pub(in crate::app) account_identified: Option<bool>,
    /// 上次登录时间（Unix 秒级时间戳）
    #[serde(default)]
    pub(in crate::app) last_login_at: Option<u64>,
}

/// 用于表示 `BiliQrLoginStart` 的数据结构。
///
/// B站二维码登录启动时返回的数据，包含二维码密钥和二维码URL，
/// 前端根据URL生成二维码图片供用户扫描。
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct BiliQrLoginStart {
    /// 二维码会话密钥，用于后续轮询登录状态
    pub(in crate::app) qrcode_key: String,
    /// 二维码内容URL，用于生成二维码图片
    pub(in crate::app) url: String,
}

/// 用于表示 `BiliQrLoginPollResult` 的数据结构。
///
/// B站二维码登录轮询结果，包含当前扫码状态（等待/已扫描/已确认/已过期）
/// 以及登录成功后的认证状态信息。
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct BiliQrLoginPollResult {
    /// 扫码状态（如 "waiting", "scanned", "confirmed", "expired"）
    pub(in crate::app) status: String,
    /// 状态描述消息
    pub(in crate::app) message: String,
    /// 登录成功后的认证状态信息，仅在确认登录后存在
    pub(in crate::app) auth: Option<BiliAuthStatus>,
}

/// 用于表示 `BiliSmsPrepare` 的数据结构。
///
/// B站短信登录前置准备数据，由服务端返回，包含极验验证所需的 token 和参数，
/// 前端需使用这些参数加载极验验证码组件。
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct BiliSmsPrepare {
    /// 极验验证会话 token
    pub(in crate::app) token: String,
    /// 极验验证 challenge 值
    pub(in crate::app) challenge: String,
    /// 极验验证 gt（产品ID）
    pub(in crate::app) gt: String,
}

/// 用于表示 `BiliSmsSendRequest` 的数据结构。
///
/// B站短信验证码发送请求，包含手机号、国家码以及极验验证参数，
/// 验证通过后B站会向手机发送登录验证码。
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct BiliSmsSendRequest {
    /// 手机号码（不含国家码）
    pub(in crate::app) phone: String,
    /// 国家码（如 "86" 表示中国）
    pub(in crate::app) country_code: String,
    /// 极验验证会话 token
    pub(in crate::app) token: String,
    /// 极验验证 challenge 值
    pub(in crate::app) challenge: String,
    /// 极验验证结果 validate
    pub(in crate::app) validate: String,
    /// 极验验证结果 seccode
    pub(in crate::app) seccode: String,
}

/// 用于表示 `BiliSmsSendResult` 的数据结构。
///
/// B站短信验证码发送结果，包含验证码密钥（用于后续登录验证）
/// 和发送结果消息。
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct BiliSmsSendResult {
    /// 短信验证码密钥，登录时需回传此值
    pub(in crate::app) captcha_key: String,
    /// 发送结果消息
    pub(in crate::app) message: String,
}

/// 用于表示 `BiliSmsLoginRequest` 的数据结构。
///
/// B站短信登录请求，用户输入手机收到的验证码后，携带手机号、
/// 国家码、验证码和 captcha_key 提交登录验证。
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct BiliSmsLoginRequest {
    /// 手机号码（不含国家码）
    pub(in crate::app) phone: String,
    /// 国家码
    pub(in crate::app) country_code: String,
    /// 手机收到的短信验证码
    pub(in crate::app) code: String,
    /// 短信发送时返回的验证码密钥
    pub(in crate::app) captcha_key: String,
}

/// 用于表示 `BiliBrowserAuthRequest` 的数据结构。
///
/// B站浏览器 cookies 认证请求，指定从哪个浏览器读取 cookies 进行登录，
/// 并可附带代理配置以便在代理环境下访问B站。
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct BiliBrowserAuthRequest {
    /// 浏览器名称（如 "chrome", "firefox", "edge"）
    pub(in crate::app) browser: String,
    /// 浏览器配置文件路径（用于多配置文件场景）
    #[serde(default)]
    pub(in crate::app) profile: Option<String>,
    /// 代理模式
    #[serde(default)]
    pub(in crate::app) proxy_mode: Option<String>,
    /// 代理服务器地址
    #[serde(default)]
    pub(in crate::app) proxy_address: Option<String>,
    /// 代理服务器端口
    #[serde(default)]
    pub(in crate::app) proxy_port: Option<String>,
    /// 代理用户名
    #[serde(default)]
    pub(in crate::app) proxy_username: Option<String>,
    /// 代理密码
    #[serde(default)]
    pub(in crate::app) proxy_password: Option<String>,
}

/// 用于表示 `YoutubeCookieFileAuthRequest` 的数据结构。
///
/// YouTube cookies 文件认证请求，指定 cookies 文件路径，
/// 用于下载需要登录才能访问的 YouTube 视频（如年龄限制视频、会员视频）。
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct YoutubeCookieFileAuthRequest {
    /// cookies 文件的完整路径
    pub(in crate::app) path: String,
    /// 代理模式
    #[serde(default)]
    pub(in crate::app) proxy_mode: Option<String>,
    /// 代理服务器地址
    #[serde(default)]
    pub(in crate::app) proxy_address: Option<String>,
    /// 代理服务器端口
    #[serde(default)]
    pub(in crate::app) proxy_port: Option<String>,
    /// 代理用户名
    #[serde(default)]
    pub(in crate::app) proxy_username: Option<String>,
    /// 代理密码
    #[serde(default)]
    pub(in crate::app) proxy_password: Option<String>,
}
