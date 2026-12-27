use serde::Deserialize;

pub const FILE: &str = "config.toml";

pub const TEMPLATE: &str = r#"# NexusBridge settings. Restart the server after editing.

# Where PLAYERS download the pack. Run nexusbridge-host to serve it, or upload
# plugins/data/NexusBridge/pack.zip to any web host. For a public server use
# your address, e.g. "http://play.example.com:8163/pack.zip"
url = "http://127.0.0.1:8163/pack.zip"

# Kick players who decline the pack
required = true
prompt = "This server uses NexusBridge custom content."

# Furniture tuning. Use 180 if furniture faces backwards.
yaw_offset = 0
# Raise or lower seated players, in blocks
seat_offset = 0.0
"#;

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub url: String,
    pub required: bool,
    pub prompt: String,
    pub yaw_offset: f32,
    pub seat_offset: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            url: "http://127.0.0.1:8163/pack.zip".into(),
            required: true,
            prompt: "This server uses NexusBridge custom content.".into(),
            yaw_offset: 0.0,
            seat_offset: 0.0,
        }
    }
}

pub async fn load() -> Result<Config, String> {
    let text = match crate::fs::read(FILE).await? {
        Some(text) => text,
        None => {
            crate::fs::write(FILE, TEMPLATE.into()).await?;
            TEMPLATE.into()
        }
    };
    toml::from_str(&text).map_err(|e| format!("invalid {FILE}: {}", e.message()))
}
