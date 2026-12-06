//! Tocar a música pedida: acha o endereço exato da faixa pelo DuckDuckGo ("estou com sorte") e deixa
//! o Spotify (`spotify:track:<id>`) ou o navegador (YouTube) tocar. Sem login e sem API.
use lalia_core::busca_web::{destino_sorte, url_sorte};
use lalia_core::Lingua;
use std::time::Duration;

pub const SITE_SPOTIFY: &str = "open.spotify.com/track";
pub const SITE_YOUTUBE: &str = "youtube.com/watch";

/// Busca "estou com sorte" (a barra invertida) restrita a um site.
pub fn url_busca(pedido: &str, site: &str) -> String {
    url_sorte(&format!("{pedido} site:{site}"), Lingua::Pt)
}

/// `n` caracteres válidos logo depois de `marca`, e o seguinte não pode continuar o id.
fn id_depois(url: &str, marca: &str, n: usize, ok: fn(char) -> bool) -> Option<String> {
    let resto = &url[url.find(marca)? + marca.len()..];
    let id: String = resto.chars().take_while(|c| ok(*c)).collect();
    (id.chars().count() == n).then_some(id)
}

/// Id (22 caracteres base62) da faixa do Spotify.
pub fn id_spotify(html: &str) -> Option<String> {
    let d = destino_sorte(html)?;
    if !d.contains("open.spotify.com/") {
        return None;
    }
    id_depois(&d, "/track/", 22, |c| c.is_ascii_alphanumeric())
}

/// Id (11 caracteres) do vídeo do YouTube.
pub fn id_youtube(html: &str) -> Option<String> {
    let d = destino_sorte(html)?;
    if !d.contains("youtube.com/") {
        return None;
    }
    id_depois(&d, "watch?v=", 11, |c| {
        c.is_ascii_alphanumeric() || c == '-' || c == '_'
    })
}

/// O título da janela do Spotify mostra "Artista - Música" quando algo toca; parado, só "Spotify...".
pub fn titulo_tocando(t: &str) -> bool {
    let t = t.trim();
    !t.starts_with("Spotify") && t.contains(" - ")
}

/// Baixa a página da busca. O pedido é só o texto da música e não vai para o log.
pub async fn achar(pedido: &str, site: &str) -> Option<String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        // Identificado como Lalia: uma consulta por pedido, sem se passar por navegador.
        .user_agent("Lalia")
        .build()
        .ok()?
        .get(url_busca(pedido, site))
        .send()
        .await
        .ok()?
        .text()
        .await
        .ok()
}

#[cfg(test)]
mod testes {
    use super::*;

    const SP: &str = r#"<html><head><meta http-equiv="refresh" content="0;url=/l/?uddg=https%3A%2F%2Fopen.spotify.com%2Ftrack%2F5BIMPccDwShpXq784RJlJp&amp;rut=ab"></head></html>"#;
    const YT: &str =
        r#"<a href="//x/l/?uddg=https%3A%2F%2Fwww.youtube.com%2Fwatch%3Fv%3Dabc_DEF-123&rut=1">"#;

    #[test]
    fn monta_a_busca() {
        assert_eq!(
            url_busca("enter  sandman metallica", SITE_SPOTIFY),
            "https://duckduckgo.com/?q=%5Center%20sandman%20metallica%20site%3Aopen.spotify.com%2Ftrack&kl=br-pt"
        );
    }

    #[test]
    fn tira_o_id_do_spotify() {
        assert_eq!(id_spotify(SP).as_deref(), Some("5BIMPccDwShpXq784RJlJp"));
        let intl = SP.replace("%2Ftrack", "%2Fintl-pt%2Ftrack");
        assert_eq!(id_spotify(&intl).as_deref(), Some("5BIMPccDwShpXq784RJlJp"));
    }

    #[test]
    fn tira_o_id_do_youtube() {
        assert_eq!(id_youtube(YT).as_deref(), Some("abc_DEF-123"));
    }

    #[test]
    fn recusa_id_invalido() {
        // curto, longo, de outro site e sem uddg
        assert!(id_spotify(&SP.replace("5BIMPccDwShpXq784RJlJp", "5BIMPcc")).is_none());
        assert!(id_spotify(&SP.replace("JlJp", "JlJpXX")).is_none());
        assert!(id_spotify(&SP.replace("open.spotify.com", "evil.com")).is_none());
        assert!(
            id_spotify(&SP.replace("5BIMPccDwShpXq784RJlJp", "5BIMPccDwShpXq784R%3BJp")).is_none()
        );
        assert!(id_spotify("<html>sem resultado</html>").is_none());
        assert!(id_youtube(&YT.replace("abc_DEF-123", "abc")).is_none());
        assert!(id_youtube(&YT.replace("abc_DEF-123", "abc_DEF-1234")).is_none());
        // um site não vale para o outro
        assert!(id_youtube(SP).is_none() && id_spotify(YT).is_none());
    }

    #[test]
    fn reconhece_o_titulo_de_quem_toca() {
        assert!(titulo_tocando("Metallica - Enter Sandman"));
        assert!(!titulo_tocando("Spotify Premium"));
        assert!(!titulo_tocando("Spotify Free"));
        assert!(!titulo_tocando("Spotify - Web Player"));
        assert!(!titulo_tocando(""));
    }
}
