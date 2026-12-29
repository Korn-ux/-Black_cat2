//! API keys in the OS keychain (Windows Credential Manager, macOS Keychain,
//! Linux keyutils), one entry per provider. Never written to a settings file.

const SERVICE: &str = "com.blackcat.app";

fn entry(provider: &str) -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, &format!("api-key:{provider}"))
}

pub fn get(provider: &str) -> Option<String> {
    entry(provider)
        .and_then(|e| e.get_password())
        .ok()
        .filter(|k| !k.is_empty())
        .or_else(|| env_fallback(provider))
}

pub fn set(provider: &str, key: &str) -> Result<(), String> {
    entry(provider)
        .and_then(|e| e.set_password(key.trim()))
        .map_err(|e| e.to_string())
}

pub fn delete(provider: &str) -> Result<(), String> {
    match entry(provider).and_then(|e| e.delete_credential()) {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

/// Developer convenience: the usual environment variables, if set.
fn env_fallback(provider: &str) -> Option<String> {
    let var = match provider {
        "anthropic" => "ANTHROPIC_API_KEY",
        "openai" => "OPENAI_API_KEY",
        "openrouter" => "OPENROUTER_API_KEY",
        "nvidia" => "NVIDIA_API_KEY",
        "gemini" => "GEMINI_API_KEY",
        "nous" => "NOUS_API_KEY",
        "elevenlabs" => "ELEVENLABS_API_KEY",
        _ => return None,
    };
    let get = |v: &str| std::env::var(v).ok().filter(|k| !k.trim().is_empty());
    // Google's own tools also read GOOGLE_API_KEY.
    get(var).or_else(|| if provider == "gemini" { get("GOOGLE_API_KEY") } else { None })
}
