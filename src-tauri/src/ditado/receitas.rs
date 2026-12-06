//! Receitas do modo Prompt: um `.md` por receita numa pasta que o usuário edita.
//! A primeira linha `# Nome` é o título; o resto é o prompt de sistema.
use serde::Serialize;
use specta::Type;
use std::path::{Path, PathBuf};

/// Última linha do prompt de sistema do modo Prompt: vale mesmo para receita antiga ou editada.
pub const REGRA_IDIOMA: &str =
    "Escreva o prompt no mesmo idioma em que o usuário falou, sem traduzir, \
mesmo que a receita acima mencione outro idioma.";

const REGRAS: &str = "Escreva no idioma em que o usuário falou, sem traduzir. Use só o que o usuário disse: não invente \
requisitos, arquivos, números nem detalhes. Mantenha nomes, comandos, termos técnicos e números \
exatamente como ditos. Responda somente com o prompt pronto, sem aspas e sem explicação.";

/// (id, conteúdo). Prompts curtos de propósito: modelo local pequeno segue melhor.
pub fn padroes() -> Vec<(&'static str, String)> {
    let r = |titulo: &str, corpo: &str| format!("# {titulo}\n\n{corpo}\n\n{REGRAS}\n");
    vec![
        (
            "claude-code",
            r(
                "Claude Code / Codex",
                "Transforme a fala do usuário num prompt para um agente de código. Estruture em: \
objetivo numa frase; contexto que ele deu; o que fazer, em passos curtos; critério de pronto e \
restrições, só se ele os mencionou. Seja direto e concreto.",
            ),
        ),
        (
            "chatgpt",
            r(
                "ChatGPT / assistente",
                "Transforme a fala do usuário num prompt claro para um assistente de conversa. \
Diga o que ele quer, para quem ou para quê, o formato da resposta e o tom, se ele disse. \
Um parágrafo curto, ou uma lista curta se houver várias partes.",
            ),
        ),
        (
            "imagem",
            r(
                "Geração de imagem",
                "Transforme a fala do usuário numa descrição para um gerador de imagens: sujeito, \
cena, estilo, luz, enquadramento e cores, só o que ele disse ou deixou claro. Uma descrição em \
frases curtas separadas por vírgula, sem listas.",
            ),
        ),
        (
            "pesquisa",
            r(
                "Pesquisa",
                "Transforme a fala do usuário numa pergunta de pesquisa objetiva: o tema, o recorte \
(período, lugar, público) e o que ele quer saber, como pergunta principal e, se for o caso, \
até três perguntas de apoio. Peça fontes se ele pediu.",
            ),
        ),
    ]
}

#[derive(Serialize, Clone, Type)]
pub struct Receita {
    pub id: String,
    pub titulo: String,
}

/// Cria a pasta e as receitas padrão que ainda não existem (nunca sobrescreve edição do usuário).
pub fn garantir(pasta: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(pasta)?;
    for (id, corpo) in padroes() {
        let p = pasta.join(format!("{id}.md"));
        if !p.exists() {
            std::fs::write(p, corpo)?;
        }
    }
    Ok(())
}

pub fn pasta(app: &tauri::AppHandle, cfg: &super::DitadoConfig) -> Result<PathBuf, String> {
    match cfg
        .pasta_receitas
        .as_deref()
        .filter(|p| !p.trim().is_empty())
    {
        Some(p) => Ok(PathBuf::from(p)),
        None => Ok(crate::portable::app_data_dir(app)
            .map_err(|e| e.to_string())?
            .join("receitas")),
    }
}

fn titulo(conteudo: &str, id: &str) -> String {
    conteudo
        .lines()
        .find_map(|l| l.trim().strip_prefix("# "))
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| id.to_string())
}

pub fn listar(pasta: &Path) -> Vec<Receita> {
    let mut v: Vec<Receita> = std::fs::read_dir(pasta)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension()? != "md" {
                return None;
            }
            let id = p.file_stem()?.to_string_lossy().to_string();
            let conteudo = std::fs::read_to_string(&p).unwrap_or_default();
            Some(Receita {
                titulo: titulo(&conteudo, &id),
                id,
            })
        })
        .collect();
    v.sort_by(|a, b| a.id.cmp(&b.id));
    v
}

/// Prompt de sistema da receita `id` (o arquivo sem a linha de título). `id` é só um nome de arquivo.
pub fn ler(pasta: &Path, id: &str) -> Result<String, String> {
    // `:` fecha "C:arquivo" (relativo a outro disco) e fluxos alternativos do NTFS.
    if id.is_empty() || id.contains(['/', '\\', '.', ':']) {
        return Err("receita inválida".into());
    }
    let conteudo = std::fs::read_to_string(pasta.join(format!("{id}.md")))
        .map_err(|e| format!("não consegui ler a receita {id}: {e}"))?;
    let corpo: Vec<&str> = conteudo
        .lines()
        .skip_while(|l| l.trim().is_empty())
        .collect();
    let corpo = match corpo.first() {
        Some(l) if l.trim_start().starts_with("# ") => &corpo[1..],
        _ => &corpo[..],
    };
    let texto = corpo.join("\n").trim().to_string();
    if texto.is_empty() {
        Err("a receita está vazia".into())
    } else {
        Ok(texto)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pasta_tmp(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("lalia-receitas-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn cria_padroes_lista_e_le_sem_titulo() {
        let p = pasta_tmp("a");
        garantir(&p).unwrap();
        let lista = listar(&p);
        assert_eq!(lista.len(), 4);
        assert!(lista
            .iter()
            .any(|r| r.id == "claude-code" && r.titulo == "Claude Code / Codex"));
        let corpo = ler(&p, "claude-code").unwrap();
        assert!(!corpo.starts_with('#') && corpo.contains("agente de código"));
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn nao_sobrescreve_edicao_nem_aceita_caminho() {
        let p = pasta_tmp("b");
        garantir(&p).unwrap();
        std::fs::write(p.join("imagem.md"), "# Minha\n\nfaça assim").unwrap();
        garantir(&p).unwrap();
        assert_eq!(ler(&p, "imagem").unwrap(), "faça assim");
        assert!(ler(&p, "../x").is_err());
        assert!(ler(&p, "C:imagem").is_err());
        let _ = std::fs::remove_dir_all(&p);
    }
}
