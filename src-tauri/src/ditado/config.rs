use serde::{Deserialize, Serialize};
use specta::Type;

/// Espelho de `lalia_core::dicionario::Entrada` (que não conhece o specta).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
pub struct EntradaDic {
    pub escrever: String,
    #[serde(default)]
    pub ouvir: Vec<String>,
    #[serde(default)]
    pub falar: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
pub struct SnippetCfg {
    pub gatilho: String,
    pub texto: String,
}

/// Nenhuma: sem remoção de hesitação nem IA. Leve: regras e hesitação. Média: Leve + IA com trava.
/// Dicionário, snippets e comandos de voz valem nos três.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum Limpeza {
    Nenhuma,
    #[default]
    Leve,
    Media,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
#[serde(default)]
pub struct DitadoConfig {
    pub limpeza: Limpeza,
    /// Servidor compatível com OpenAI. Padrão: Ollama local.
    pub ia_url: String,
    pub ia_modelo: String,
    /// Usa a IA da Lalia (llama-server no próprio PC) no lugar de `ia_url`/`ia_modelo`/chave.
    pub ia_lalia: bool,
    /// Id do modelo da IA da Lalia (ver `ia_local::MODELOS`).
    pub ia_local_modelo: String,
    /// Pasta da IA da Lalia (motor e modelos). Vazio: pasta padrão, gravada no primeiro download.
    pub ia_local_pasta: String,
    pub comandos_voz: bool,
    pub dicionario: Vec<EntradaDic>,
    pub snippets: Vec<SnippetCfg>,
    /// Id (nome do arquivo sem `.md`) da receita do modo Prompt.
    pub receita: String,
    pub prompt_previa: bool,
    pub pasta_receitas: Option<String>,
    /// Legado: as notas ficam na pasta de arquivos (`pastas`). Não é mais lido.
    pub pasta_notas: Option<String>,
    /// Notas rápidas: a IA põe título e tags no nome e no front matter. Desligado por padrão.
    pub organizar_notas_ia: bool,
    /// Correções do histórico: a IA confirma se o trecho vale ir ao Dicionário. Desligado por padrão.
    pub aprender_ia: bool,
    /// `custom_words` já virou dicionário.
    pub migrado: bool,
    /// Mostra o texto enquanto fala, também em modelos que não transmitem.
    pub previa_ao_vivo: bool,
    /// Para a gravação depois de tanto tempo sem fala (segundos). 0 desliga.
    pub parar_silencio_seg: u32,
    /// Guarda cada ditado no histórico. Desligado: nada vai ao banco.
    pub guardar_historico: bool,
    /// Guarda também o áudio (só faz efeito com o histórico ligado).
    pub guardar_audio: bool,
    // ouvir o ditado: "nao" (padrão), "antes" (lê e espera "cola") ou "depois" (lê ao colar).
    pub ouvir_ditado: String,
    /// Dicas de primeiro uso que a pessoa já viu (ids, ver `DicaUso`).
    pub dicas_vistas: Vec<String>,
    // "Traduzir todo ditado para": "" (desligado) ou o código de um `Destino` (en, es, fr, it, de, pt).
    pub traduzir_para: String,
}

impl Default for DitadoConfig {
    fn default() -> Self {
        Self {
            limpeza: Limpeza::default(),
            ia_url: "http://localhost:11434/v1".into(),
            ia_modelo: String::new(),
            ia_lalia: false,
            ia_local_modelo: String::new(),
            ia_local_pasta: String::new(),
            comandos_voz: true,
            dicionario: Vec::new(),
            snippets: Vec::new(),
            receita: "claude-code".into(),
            prompt_previa: true,
            pasta_receitas: None,
            pasta_notas: None,
            organizar_notas_ia: false,
            aprender_ia: false,
            migrado: false,
            previa_ao_vivo: true,
            parar_silencio_seg: 60,
            guardar_historico: true,
            guardar_audio: true,
            ouvir_ditado: "nao".into(),
            dicas_vistas: Vec::new(),
            traduzir_para: String::new(),
        }
    }
}

impl DitadoConfig {
    pub fn entradas(&self) -> Vec<lalia_core::dicionario::Entrada> {
        self.dicionario
            .iter()
            .map(|e| lalia_core::dicionario::Entrada {
                escrever: e.escrever.clone(),
                ouvir: e.ouvir.clone(),
                falar: e.falar.clone(),
            })
            .collect()
    }

    pub fn snippets_core(&self) -> Vec<lalia_core::snippets::Snippet> {
        self.snippets
            .iter()
            .map(|s| lalia_core::snippets::Snippet {
                gatilho: s.gatilho.clone(),
                texto: s.texto.clone(),
            })
            .collect()
    }

    /// Termos que a IA não pode perder.
    pub fn termos(&self) -> Vec<String> {
        self.dicionario
            .iter()
            .map(|e| e.escrever.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect()
    }

    /// `custom_words` (o que o motor recebe como vocabulário) acompanha o dicionário.
    pub fn palavras(&self) -> Vec<String> {
        self.termos()
    }

    /// Passa `custom_words` (lista antiga) para o dicionário, uma vez. Devolve se mudou algo.
    pub fn migrar(&mut self, custom_words: &[String]) -> bool {
        if self.migrado {
            return false;
        }
        let antes = self.dicionario.len();
        for w in custom_words {
            let w = w.trim();
            if !w.is_empty() && !self.dicionario.iter().any(|e| e.escrever == w) {
                self.dicionario.push(EntradaDic {
                    escrever: w.to_string(),
                    ouvir: vec![],
                    falar: None,
                });
            }
        }
        self.migrado = true;
        self.dicionario.len() != antes
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn migra_custom_words_uma_vez() {
        let mut c = DitadoConfig::default();
        let w = vec!["Kubernetes".to_string(), " ".into(), "Kubernetes".into()];
        assert!(c.migrar(&w));
        assert_eq!(c.dicionario.len(), 1);
        assert_eq!(c.termos(), vec!["Kubernetes".to_string()]);
        assert!(!c.migrar(&["Outro".to_string()]));
        assert_eq!(c.dicionario.len(), 1);
    }

    #[test]
    fn padroes_de_instalacao_nova() {
        let c = DitadoConfig::default();
        assert_eq!(c.limpeza, Limpeza::Leve);
        assert_eq!(c.ia_url, "http://localhost:11434/v1");
        // Toda IA começa desligada: sem modelo, a pílula não mostra o ponto da IA.
        assert_eq!(super::super::ia::estado(&c), "desligada");
        assert!(!c.organizar_notas_ia && !c.aprender_ia);
        // tradução desligada, e uma configuração antiga (sem o campo) abre igual.
        assert_eq!(c.traduzir_para, "");
        let antiga: DitadoConfig = serde_json::from_str(r#"{"comandos_voz":false}"#).unwrap();
        assert_eq!(antiga.traduzir_para, "");
        assert!(!crate::voz::VozConfig::default().resumir_antes);
    }
}
