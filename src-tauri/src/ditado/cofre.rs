//! Chave da IA no Cofre de Credenciais do Windows. Nunca vai para o JSON de configurações.

#[cfg(windows)]
fn entrada() -> Result<keyring::Entry, String> {
    keyring::Entry::new("lalia", "ia-chave").map_err(|e| e.to_string())
}

#[cfg(windows)]
pub fn ler() -> Option<String> {
    entrada()
        .ok()?
        .get_password()
        .ok()
        .filter(|k| !k.is_empty())
}

#[cfg(windows)]
pub fn guardar(chave: &str) -> Result<(), String> {
    let e = entrada()?;
    if chave.trim().is_empty() {
        return match e.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(err.to_string()),
        };
    }
    e.set_password(chave.trim()).map_err(|e| e.to_string())
}

#[cfg(not(windows))]
pub fn ler() -> Option<String> {
    None
}

#[cfg(not(windows))]
pub fn guardar(_chave: &str) -> Result<(), String> {
    Err("O cofre de credenciais só existe no Windows nesta versão".into())
}
