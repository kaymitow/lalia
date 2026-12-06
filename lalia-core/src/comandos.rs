//! Comandos de voz ("nova linha", "ponto final", "apaga isso", "envia"...).
//! Só valem quando a frase é o comando inteiro, separada por pontuação. Uso normal não muda.

use crate::trava::{minusculo_sem_acento, Regras};
use crate::Lingua; //

#[derive(Clone, Debug, PartialEq)]
pub struct Resultado {
    pub texto: String,
    pub enviar: bool,
}

#[derive(Clone, Copy)]
enum Acao {
    Pontuacao(char),
    Quebra(&'static str),
    Abre(char),
    Fecha(char),
    Apaga,
    Envia,
    Travessao,
    /// Vale para tudo que já foi ditado neste ditado.
    Maiusculo,
}

/// Onde o comando aparece na tela de comandos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Categoria {
    Pontuacao,
    Formatacao,
    Edicao,
    Leitura,
    Ia,
}

impl Categoria {
    pub fn nome(self) -> &'static str {
        match self {
            Categoria::Pontuacao => "pontuacao",
            Categoria::Formatacao => "formatacao",
            Categoria::Edicao => "edicao",
            Categoria::Leitura => "leitura",
            Categoria::Ia => "ia",
        }
    }
}

/// Comando que mexe no texto ditado. Vale só na frase separada por pontuação (ver `aplicar`).
struct Texto {
    id: &'static str,
    categoria: Categoria,
    /// Formas faladas, com acento como se escreve. A primeira é o exemplo do catálogo.
    frases: &'static [&'static str],
    acao: Acao,
}

const TEXTO: &[Texto] = &[
    Texto {
        id: "nova_linha",
        categoria: Categoria::Formatacao,
        frases: &["nova linha"],
        acao: Acao::Quebra("\n"),
    },
    Texto {
        id: "novo_paragrafo",
        categoria: Categoria::Formatacao,
        frases: &["novo parágrafo"],
        acao: Acao::Quebra("\n\n"),
    },
    Texto {
        id: "nova_lista",
        categoria: Categoria::Formatacao,
        frases: &["nova lista", "novo item"],
        acao: Acao::Quebra("\n- "),
    },
    Texto {
        id: "ponto_final",
        categoria: Categoria::Pontuacao,
        frases: &["ponto final"],
        acao: Acao::Pontuacao('.'),
    },
    Texto {
        id: "virgula",
        categoria: Categoria::Pontuacao,
        frases: &["vírgula"],
        acao: Acao::Pontuacao(','),
    },
    Texto {
        id: "ponto_interrogacao",
        categoria: Categoria::Pontuacao,
        frases: &["ponto de interrogação"],
        acao: Acao::Pontuacao('?'),
    },
    Texto {
        id: "ponto_exclamacao",
        categoria: Categoria::Pontuacao,
        frases: &["ponto de exclamação"],
        acao: Acao::Pontuacao('!'),
    },
    Texto {
        id: "dois_pontos",
        categoria: Categoria::Pontuacao,
        frases: &["dois pontos"],
        acao: Acao::Pontuacao(':'),
    },
    Texto {
        id: "travessao",
        categoria: Categoria::Formatacao,
        frases: &["travessão"],
        acao: Acao::Travessao,
    },
    Texto {
        id: "abre_aspas",
        categoria: Categoria::Formatacao,
        frases: &["abre aspas"],
        acao: Acao::Abre('“'),
    },
    Texto {
        id: "fecha_aspas",
        categoria: Categoria::Formatacao,
        frases: &["fecha aspas"],
        acao: Acao::Fecha('”'),
    },
    Texto {
        id: "abre_parenteses",
        categoria: Categoria::Formatacao,
        frases: &["abre parênteses"],
        acao: Acao::Abre('('),
    },
    Texto {
        id: "fecha_parenteses",
        categoria: Categoria::Formatacao,
        frases: &["fecha parênteses"],
        acao: Acao::Fecha(')'),
    },
    Texto {
        id: "tudo_maiusculo",
        categoria: Categoria::Formatacao,
        frases: &["tudo maiúsculo"],
        acao: Acao::Maiusculo,
    },
    Texto {
        id: "apaga_isso",
        categoria: Categoria::Edicao,
        frases: &["apaga a última frase", "apaga isso"],
        acao: Acao::Apaga,
    },
    Texto {
        id: "envia",
        categoria: Categoria::Edicao,
        frases: &["envia", "enviar mensagem"],
        acao: Acao::Envia,
    },
];

/// Os comandos de texto em inglês: mesmos `id`s e ações do português.
const TEXTO_EN: &[Texto] = &[
    Texto {
        id: "nova_linha",
        categoria: Categoria::Formatacao,
        frases: &["new line"],
        acao: Acao::Quebra("\n"),
    },
    Texto {
        id: "novo_paragrafo",
        categoria: Categoria::Formatacao,
        frases: &["new paragraph"],
        acao: Acao::Quebra("\n\n"),
    },
    Texto {
        id: "nova_lista",
        categoria: Categoria::Formatacao,
        frases: &["new list", "new item", "new bullet"],
        acao: Acao::Quebra("\n- "),
    },
    Texto {
        id: "ponto_final",
        categoria: Categoria::Pontuacao,
        frases: &["period", "full stop"],
        acao: Acao::Pontuacao('.'),
    },
    Texto {
        id: "virgula",
        categoria: Categoria::Pontuacao,
        frases: &["comma"],
        acao: Acao::Pontuacao(','),
    },
    Texto {
        id: "ponto_interrogacao",
        categoria: Categoria::Pontuacao,
        frases: &["question mark"],
        acao: Acao::Pontuacao('?'),
    },
    Texto {
        id: "ponto_exclamacao",
        categoria: Categoria::Pontuacao,
        frases: &["exclamation mark", "exclamation point"],
        acao: Acao::Pontuacao('!'),
    },
    Texto {
        id: "dois_pontos",
        categoria: Categoria::Pontuacao,
        frases: &["colon"],
        acao: Acao::Pontuacao(':'),
    },
    Texto {
        id: "travessao",
        categoria: Categoria::Formatacao,
        frases: &["dash", "em dash"],
        acao: Acao::Travessao,
    },
    Texto {
        id: "abre_aspas",
        categoria: Categoria::Formatacao,
        frases: &["open quote", "open quotes"],
        acao: Acao::Abre('“'),
    },
    Texto {
        id: "fecha_aspas",
        categoria: Categoria::Formatacao,
        frases: &["close quote", "close quotes"],
        acao: Acao::Fecha('”'),
    },
    Texto {
        id: "abre_parenteses",
        categoria: Categoria::Formatacao,
        frases: &["open parenthesis", "open paren"],
        acao: Acao::Abre('('),
    },
    Texto {
        id: "fecha_parenteses",
        categoria: Categoria::Formatacao,
        frases: &["close parenthesis", "close paren"],
        acao: Acao::Fecha(')'),
    },
    Texto {
        id: "tudo_maiusculo",
        categoria: Categoria::Formatacao,
        frases: &["all caps"],
        acao: Acao::Maiusculo,
    },
    Texto {
        id: "apaga_isso",
        categoria: Categoria::Edicao,
        frases: &["delete that", "delete the last sentence", "scratch that"],
        acao: Acao::Apaga,
    },
    Texto {
        id: "envia",
        categoria: Categoria::Edicao,
        frases: &["send", "send message"],
        acao: Acao::Envia,
    },
];

/// A tabela de comandos de texto da língua.
fn tabela_texto(l: Lingua) -> &'static [Texto] {
    match l {
        Lingua::Pt => TEXTO,
        Lingua::En => TEXTO_EN,
    }
}

/// Comando que não mexe no texto ditado: o app o trata à parte (leitura, desfazer, IA).
/// Vale só quando a fala inteira é a frase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intencao {
    Desfazer,
    /// Lê em voz alta o texto selecionado.
    LerSelecao,
    LeDeNovo,
    ParaDeLer,
    MaisRapido,
    MaisDevagar,
    Ia(Tarefa),
    // ouvir antes de enviar e ouvir depois.
    /// Lê em voz alta o último ditado.
    LerUltimo,
    /// Guarda o último texto na fila "Ouvir depois".
    OuvirDepois,
    /// Cola o texto que está esperando na pílula ("ouvir antes de enviar").
    Colar,
    /// Descarta o texto que está esperando na pílula.
    Descartar,
}

/// O que a IA faz com o texto selecionado (comando por voz, modo Comando).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tarefa {
    Formal,
    Informal,
    Resumir,
    // traduz para um dos idiomas de `Destino`.
    Traduzir(Destino),
    CorrigirGramatica,
    EmLista,
    ResponderEmail,
    Explicar,
}

/// Idiomas para os quais a IA traduz ("traduz para o espanhol", opção "Traduzir todo ditado para").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destino {
    Ingles,
    Espanhol,
    Frances,
    Italiano,
    Alemao,
    Portugues,
}

impl Destino {
    pub const TODOS: [Destino; 6] = [
        Destino::Ingles,
        Destino::Espanhol,
        Destino::Frances,
        Destino::Italiano,
        Destino::Alemao,
        Destino::Portugues,
    ];

    /// Código salvo na configuração.
    pub fn codigo(self) -> &'static str {
        match self {
            Destino::Ingles => "en",
            Destino::Espanhol => "es",
            Destino::Frances => "fr",
            Destino::Italiano => "it",
            Destino::Alemao => "de",
            Destino::Portugues => "pt",
        }
    }

    /// Do código da configuração. Vazio ou desconhecido: `None` (tradução desligada).
    pub fn de_codigo(codigo: &str) -> Option<Destino> {
        Destino::TODOS
            .into_iter()
            .find(|d| d.codigo() == codigo.trim())
    }

    /// O nome na fala do usuário, sem acento: "ingles", "english"...
    fn nome_falado(self, lingua: Lingua) -> &'static str {
        match (lingua, self) {
            (Lingua::Pt, Destino::Ingles) => "ingles",
            (Lingua::Pt, Destino::Espanhol) => "espanhol",
            (Lingua::Pt, Destino::Frances) => "frances",
            (Lingua::Pt, Destino::Italiano) => "italiano",
            (Lingua::Pt, Destino::Alemao) => "alemao",
            (Lingua::Pt, Destino::Portugues) => "portugues",
            (Lingua::En, Destino::Ingles) => "english",
            (Lingua::En, Destino::Espanhol) => "spanish",
            (Lingua::En, Destino::Frances) => "french",
            (Lingua::En, Destino::Italiano) => "italian",
            (Lingua::En, Destino::Alemao) => "german",
            (Lingua::En, Destino::Portugues) => "portuguese",
        }
    }
}

impl Intencao {
    pub fn precisa_ia(self) -> bool {
        matches!(self, Intencao::Ia(_))
    }
}

impl Tarefa {
    /// O que a trava confere na resposta. Resumo, resposta de e-mail e explicação deixam números e
    /// termos de fora de propósito; a resposta de e-mail pode abrir com "Claro"; a explicação só é
    /// lida em voz e nunca troca o texto.
    pub fn regras(self) -> Regras {
        let sem_perda = Regras {
            perdido: false,
            ..Regras::PROMPT
        };
        match self {
            Tarefa::Formal | Tarefa::Informal | Tarefa::CorrigirGramatica | Tarefa::EmLista => {
                Regras::PROMPT
            }
            Tarefa::Resumir => sem_perda,
            // "três" vira "three" e o separador inverte ("1.000" -> "1,000", "5,5" -> "5.5"): a
            // trava lê como outro número. Traduzir não confere número inventado, só a conversa.
            Tarefa::Traduzir(_) => Regras {
                inventado: false,
                ..sem_perda
            },
            Tarefa::ResponderEmail => Regras {
                conversa: false,
                ..sem_perda
            },
            Tarefa::Explicar => Regras {
                conversa: false,
                inventado: false,
                perdido: false,
                tamanho: false,
            },
        }
    }

    /// Instrução para a IA. Manda fazer a tarefa: sem sermão, sem recusa. Mantém o idioma do
    /// texto (só `Traduzir` muda de idioma, a pedido); a explicação sai na língua do usuário.
    pub fn instrucao(self, lingua: Lingua) -> &'static str {
        match (lingua, self) {
            (Lingua::Pt, Tarefa::Formal) => {
                "Reescreva o texto em tom formal, mantendo o sentido, os fatos e os números. Mantenha o idioma do texto, sem traduzir."
            }
            (Lingua::Pt, Tarefa::Informal) => {
                "Reescreva o texto em tom informal e natural, mantendo o sentido, os fatos e os números. Mantenha o idioma do texto, sem traduzir."
            }
            (Lingua::Pt, Tarefa::Resumir) => {
                "Resuma o texto em poucas frases, mantendo os fatos e os números importantes. Escreva no idioma do texto, sem traduzir."
            }
            (Lingua::Pt, Tarefa::Traduzir(Destino::Ingles)) => {
                "Traduza o texto para o inglês, mantendo o sentido e os números."
            }
            (Lingua::Pt, Tarefa::Traduzir(Destino::Espanhol)) => {
                "Traduza o texto para o espanhol, mantendo o sentido e os números."
            }
            (Lingua::Pt, Tarefa::Traduzir(Destino::Frances)) => {
                "Traduza o texto para o francês, mantendo o sentido e os números."
            }
            (Lingua::Pt, Tarefa::Traduzir(Destino::Italiano)) => {
                "Traduza o texto para o italiano, mantendo o sentido e os números."
            }
            (Lingua::Pt, Tarefa::Traduzir(Destino::Alemao)) => {
                "Traduza o texto para o alemão, mantendo o sentido e os números."
            }
            (Lingua::Pt, Tarefa::Traduzir(Destino::Portugues)) => {
                "Traduza o texto para o português, mantendo o sentido e os números."
            }
            (Lingua::Pt, Tarefa::CorrigirGramatica) => {
                "Corrija a gramática, a ortografia e a pontuação do texto, sem mudar o sentido                  e sem trocar palavras à toa. Mantenha o idioma do texto, sem traduzir."
            }
            (Lingua::Pt, Tarefa::EmLista) => {
                "Transforme o texto numa lista, com um item por linha começando com \"- \". Mantenha o idioma do texto, sem traduzir."
            }
            (Lingua::Pt, Tarefa::ResponderEmail) => {
                "Escreva uma resposta curta e cortês a este e-mail, no idioma do e-mail,                  respondendo ao que ele pede. Não invente fatos, datas nem valores."
            }
            (Lingua::Pt, Tarefa::Explicar) => {
                "Explique o texto de forma clara e curta, em português do Brasil,                  como para quem não conhece o assunto. Não acrescente números que não estejam no texto."
            }
            (Lingua::En, Tarefa::Formal) => {
                "Rewrite the text in a formal tone, keeping the meaning, the facts and the numbers. Keep the language of the text, do not translate."
            }
            (Lingua::En, Tarefa::Informal) => {
                "Rewrite the text in an informal, natural tone, keeping the meaning, the facts and the numbers. Keep the language of the text, do not translate."
            }
            (Lingua::En, Tarefa::Resumir) => {
                "Summarize the text in a few sentences, keeping the important facts and numbers. Write in the language of the text, do not translate."
            }
            (Lingua::En, Tarefa::Traduzir(Destino::Ingles)) => {
                "Translate the text into English, keeping the meaning and the numbers."
            }
            (Lingua::En, Tarefa::Traduzir(Destino::Espanhol)) => {
                "Translate the text into Spanish, keeping the meaning and the numbers."
            }
            (Lingua::En, Tarefa::Traduzir(Destino::Frances)) => {
                "Translate the text into French, keeping the meaning and the numbers."
            }
            (Lingua::En, Tarefa::Traduzir(Destino::Italiano)) => {
                "Translate the text into Italian, keeping the meaning and the numbers."
            }
            (Lingua::En, Tarefa::Traduzir(Destino::Alemao)) => {
                "Translate the text into German, keeping the meaning and the numbers."
            }
            (Lingua::En, Tarefa::Traduzir(Destino::Portugues)) => {
                "Translate the text into Portuguese, keeping the meaning and the numbers."
            }
            (Lingua::En, Tarefa::CorrigirGramatica) => {
                "Fix the grammar, spelling and punctuation of the text without changing the meaning                  and without swapping words needlessly. Keep the language of the text, do not translate."
            }
            (Lingua::En, Tarefa::EmLista) => {
                "Turn the text into a list, one item per line starting with \"- \". Keep the language of the text, do not translate."
            }
            (Lingua::En, Tarefa::ResponderEmail) => {
                "Write a short, courteous reply to this email, in the language of the email,                  answering what it asks. Do not invent facts, dates or amounts."
            }
            (Lingua::En, Tarefa::Explicar) => {
                "Explain the text clearly and briefly, in English,                  as for someone who does not know the subject. Do not add numbers that are not in the text."
            }
        }
    }
}

struct Intento {
    id: &'static str,
    categoria: Categoria,
    frases: &'static [&'static str],
    intencao: Intencao,
}

const INTENTOS: &[Intento] = &[
    Intento {
        id: "desfazer",
        categoria: Categoria::Edicao,
        frases: &["desfaz"],
        intencao: Intencao::Desfazer,
    },
    Intento {
        id: "le_isso",
        categoria: Categoria::Leitura,
        frases: &["lê isso", "lê isto", "leia isso", "leia isto"],
        intencao: Intencao::LerSelecao,
    },
    Intento {
        id: "le_de_novo",
        categoria: Categoria::Leitura,
        frases: &["lê de novo"],
        intencao: Intencao::LeDeNovo,
    },
    Intento {
        id: "para_de_ler",
        categoria: Categoria::Leitura,
        frases: &["para de ler"],
        intencao: Intencao::ParaDeLer,
    },
    Intento {
        id: "mais_rapido",
        categoria: Categoria::Leitura,
        frases: &["mais rápido"],
        intencao: Intencao::MaisRapido,
    },
    Intento {
        id: "mais_devagar",
        categoria: Categoria::Leitura,
        frases: &["mais devagar"],
        intencao: Intencao::MaisDevagar,
    },
    // ouvir antes de enviar e ouvir depois.
    Intento {
        id: "le_ultimo",
        categoria: Categoria::Leitura,
        frases: &[
            "lê o que eu escrevi",
            "lê o que escrevi",
            "leia o que eu escrevi",
        ],
        intencao: Intencao::LerUltimo,
    },
    Intento {
        id: "ouvir_depois",
        categoria: Categoria::Leitura,
        frases: &["guarda para ouvir depois", "guarda isso para ouvir depois"],
        intencao: Intencao::OuvirDepois,
    },
    Intento {
        id: "cola",
        categoria: Categoria::Edicao,
        frases: &["cola"],
        intencao: Intencao::Colar,
    },
    Intento {
        id: "descarta",
        categoria: Categoria::Edicao,
        frases: &["descarta"],
        intencao: Intencao::Descartar,
    },
    Intento {
        id: "ia_formal",
        categoria: Categoria::Ia,
        frases: &["deixa formal"],
        intencao: Intencao::Ia(Tarefa::Formal),
    },
    Intento {
        id: "ia_informal",
        categoria: Categoria::Ia,
        frases: &["deixa informal"],
        intencao: Intencao::Ia(Tarefa::Informal),
    },
    Intento {
        id: "ia_resumir",
        categoria: Categoria::Ia,
        frases: &["resume", "resumir"],
        intencao: Intencao::Ia(Tarefa::Resumir),
    },
    Intento {
        id: "ia_traduzir_ingles",
        categoria: Categoria::Ia,
        frases: &["traduz para o inglês"],
        intencao: Intencao::Ia(Tarefa::Traduzir(Destino::Ingles)),
    },
    Intento {
        id: "ia_corrigir_gramatica",
        categoria: Categoria::Ia,
        frases: &["corrige a gramática"],
        intencao: Intencao::Ia(Tarefa::CorrigirGramatica),
    },
    Intento {
        id: "ia_em_lista",
        categoria: Categoria::Ia,
        frases: &["transforma em lista"],
        intencao: Intencao::Ia(Tarefa::EmLista),
    },
    Intento {
        id: "ia_responder_email",
        categoria: Categoria::Ia,
        frases: &["responde a este e-mail", "responde a este email"],
        intencao: Intencao::Ia(Tarefa::ResponderEmail),
    },
    Intento {
        id: "ia_explicar",
        categoria: Categoria::Ia,
        frases: &["explica isto", "explica isso"],
        intencao: Intencao::Ia(Tarefa::Explicar),
    },
];

/// Os comandos de leitura, desfazer e IA em inglês.
const INTENTOS_EN: &[Intento] = &[
    Intento {
        id: "desfazer",
        categoria: Categoria::Edicao,
        frases: &["undo"],
        intencao: Intencao::Desfazer,
    },
    Intento {
        id: "le_isso",
        categoria: Categoria::Leitura,
        frases: &["read this", "read that", "read the selection"],
        intencao: Intencao::LerSelecao,
    },
    Intento {
        id: "le_de_novo",
        categoria: Categoria::Leitura,
        frases: &["read it again", "read again"],
        intencao: Intencao::LeDeNovo,
    },
    Intento {
        id: "para_de_ler",
        categoria: Categoria::Leitura,
        frases: &["stop reading"],
        intencao: Intencao::ParaDeLer,
    },
    Intento {
        id: "mais_rapido",
        categoria: Categoria::Leitura,
        frases: &["faster", "read faster"],
        intencao: Intencao::MaisRapido,
    },
    Intento {
        id: "mais_devagar",
        categoria: Categoria::Leitura,
        frases: &["slower", "read slower"],
        intencao: Intencao::MaisDevagar,
    },
    Intento {
        id: "le_ultimo",
        categoria: Categoria::Leitura,
        frases: &["read what I wrote", "read back what I wrote"],
        intencao: Intencao::LerUltimo,
    },
    Intento {
        id: "ouvir_depois",
        categoria: Categoria::Leitura,
        frases: &["save this for later", "save for later"],
        intencao: Intencao::OuvirDepois,
    },
    Intento {
        id: "cola",
        categoria: Categoria::Edicao,
        frases: &["paste"],
        intencao: Intencao::Colar,
    },
    Intento {
        id: "descarta",
        categoria: Categoria::Edicao,
        frases: &["discard"],
        intencao: Intencao::Descartar,
    },
    Intento {
        id: "ia_formal",
        categoria: Categoria::Ia,
        frases: &["make it formal"],
        intencao: Intencao::Ia(Tarefa::Formal),
    },
    Intento {
        id: "ia_informal",
        categoria: Categoria::Ia,
        frases: &["make it informal", "make it casual"],
        intencao: Intencao::Ia(Tarefa::Informal),
    },
    Intento {
        id: "ia_resumir",
        categoria: Categoria::Ia,
        frases: &["summarize", "summarize this"],
        intencao: Intencao::Ia(Tarefa::Resumir),
    },
    Intento {
        id: "ia_corrigir_gramatica",
        categoria: Categoria::Ia,
        frases: &["fix the grammar", "correct the grammar"],
        intencao: Intencao::Ia(Tarefa::CorrigirGramatica),
    },
    Intento {
        id: "ia_em_lista",
        categoria: Categoria::Ia,
        frases: &["turn it into a list", "make it a list"],
        intencao: Intencao::Ia(Tarefa::EmLista),
    },
    Intento {
        id: "ia_responder_email",
        categoria: Categoria::Ia,
        frases: &["reply to this email", "reply to this e-mail"],
        intencao: Intencao::Ia(Tarefa::ResponderEmail),
    },
    Intento {
        id: "ia_explicar",
        categoria: Categoria::Ia,
        frases: &["explain this", "explain that"],
        intencao: Intencao::Ia(Tarefa::Explicar),
    },
    Intento {
        id: "ia_traduzir_ingles",
        categoria: Categoria::Ia,
        frases: &["translate to Spanish"],
        intencao: Intencao::Ia(Tarefa::Traduzir(Destino::Espanhol)),
    },
];

/// A tabela de comandos de leitura, desfazer e IA da língua.
fn tabela_intentos(l: Lingua) -> &'static [Intento] {
    match l {
        Lingua::Pt => INTENTOS,
        Lingua::En => INTENTOS_EN,
    }
}

/// Entrada do catálogo de comandos (a tela "Comandos de voz" e as dicas do Início leem daqui).
/// `frase` é o exemplo na língua pedida; o nome vem das traduções `lalia.voz.comandos.<id>.*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Comando {
    pub id: &'static str,
    pub categoria: Categoria,
    pub precisa_ia: bool,
    pub frase: &'static str,
}

/// Todos os comandos de voz: os de texto, depois os de leitura e IA.
pub fn catalogo(lingua: Lingua) -> Vec<Comando> {
    let texto = tabela_texto(lingua).iter().map(|t| Comando {
        id: t.id,
        categoria: t.categoria,
        precisa_ia: false,
        frase: t.frases[0],
    });
    let intentos = tabela_intentos(lingua).iter().map(|i| Comando {
        id: i.id,
        categoria: i.categoria,
        precisa_ia: i.intencao.precisa_ia(),
        frase: i.frases[0],
    });
    texto.chain(intentos).collect()
}

/// Fala inteira que é um comando de leitura, desfazer ou IA. Ignora caixa, acento e pontuação
/// nas pontas. Frase dentro de outra fala não conta.
pub fn intencao(texto: &str, lingua: Lingua) -> Option<Intencao> {
    let nucleo = texto.trim_matches(|c: char| {
        c.is_whitespace() || matches!(c, '.' | ',' | '!' | '?' | '…' | ';' | ':')
    });
    let k = chave(nucleo);
    tabela_intentos(lingua)
        .iter()
        .find(|i| i.frases.iter().any(|f| chave(f) == k))
        .map(|i| i.intencao)
        // "traduz para o espanhol" (qualquer idioma de `Destino`).
        .or_else(|| {
            let palavras: Vec<&str> = k.split_whitespace().collect();
            pedido_traducao(&palavras, lingua).map(|d| Intencao::Ia(Tarefa::Traduzir(d)))
        })
}

/// As palavras (sem acento nem caixa) são, inteiras, um pedido de tradução: "traduz para o
/// espanhol", "traduza pro francês", "translate into German". Idioma fora de `Destino`: `None`.
/// Sem "traduzir": "pediu para traduzir para o inglês" é narração, não pedido.
fn pedido_traducao(palavras: &[&str], lingua: Lingua) -> Option<Destino> {
    let (verbo, resto): (&[&str], &[&str]) = match lingua {
        Lingua::Pt => (&["traduz", "traduza"], palavras.get(1..)?),
        Lingua::En => (&["translate"], palavras.get(1..)?),
    };
    if !verbo.contains(palavras.first()?) {
        return None;
    }
    let liga: &[&[&str]] = match lingua {
        Lingua::Pt => &[
            &["para", "o"],
            &["para", "a"],
            &["para"],
            &["pra", "o"],
            &["pra"],
            &["pro"],
        ],
        Lingua::En => &[&["to"], &["into"], &["to", "the"], &["into", "the"]],
    };
    liga.iter().find_map(|l| {
        let nome = resto.strip_prefix(*l)?;
        let [nome] = nome else { return None };
        Destino::TODOS
            .into_iter()
            .find(|d| d.nome_falado(lingua) == *nome)
    })
}

/// Fim de ditado que pede tradução ("..., traduz para o inglês"). Devolve o texto sem o pedido e o
/// idioma. Como `gatilho_nota`: só vale como as últimas palavras e com texto antes.
pub fn gatilho_traducao(texto: &str, lingua: Lingua) -> Option<(String, Destino)> {
    let (fim, palavras) = palavras_do_fim(texto);
    // o pedido tem de 3 a 5 palavras ("traduz pro francês" ... "translate into the German")
    (3..=5).filter(|&n| palavras.len() > n).find_map(|n| {
        let cauda: Vec<&str> = palavras[palavras.len() - n..]
            .iter()
            .map(|(_, k)| k.as_str())
            .collect();
        let d = pedido_traducao(&cauda, lingua)?;
        Some((corpo_antes(fim, palavras[palavras.len() - n].0)?, d))
    })
}

/// Forma comparável: minúscula, sem acento, espaços simples.
fn chave(s: &str) -> String {
    minusculo_sem_acento(s)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Trecho entre pontuações. `nucleo` é a fala, `sinais` a pontuação, `cauda` o espaço final.
/// A concatenação de `inteiro` é o texto original.
struct Seg<'a> {
    inteiro: &'a str,
    nucleo: &'a str,
    sinais: &'a str,
    cauda: &'a str,
}

impl Seg<'_> {
    /// Termina frase, e não só uma oração separada por vírgula?
    fn forte(&self) -> bool {
        self.sinais.contains(['.', '!', '?', '…']) || self.cauda.contains('\n')
    }
}

struct Saida {
    texto: String,
    /// Até aqui é quebra pedida por comando: a limpeza de sobras não passa daqui.
    piso: usize,
    /// Onde começa cada frase, para "apaga isso".
    inicios: Vec<usize>,
    nova_frase: bool,
}

impl Saida {
    fn apara(&mut self, sobra: &[char]) {
        while self.texto.len() > self.piso
            && self
                .texto
                .ends_with(|c: char| c.is_whitespace() || sobra.contains(&c))
        {
            self.texto.pop();
        }
        while self.inicios.last().is_some_and(|&p| p > self.texto.len()) {
            self.inicios.pop();
        }
    }

    fn marca(&mut self) {
        if self.nova_frase {
            self.inicios.push(self.texto.len());
            self.nova_frase = false;
        }
    }

    fn em_linha_nova(&self) -> bool {
        self.piso > 0 && self.texto.len() == self.piso
    }

    /// Caixa alta no que já foi escrito. Recalcula as posições guardadas, que mudam de tamanho
    /// quando o caractere muda (ß vira SS).
    fn maiusculas(&mut self) {
        let mut mapa = vec![0usize; self.texto.len() + 1];
        let mut novo = String::with_capacity(self.texto.len());
        for (i, c) in self.texto.char_indices() {
            mapa[i..i + c.len_utf8()].fill(novo.len());
            novo.extend(c.to_uppercase());
        }
        mapa[self.texto.len()] = novo.len();
        self.piso = mapa[self.piso.min(self.texto.len())];
        for p in &mut self.inicios {
            *p = mapa[*p];
        }
        self.texto = novo;
    }
}

/// Fim de ditado que manda salvar como nota ("anota isso", "salva como nota"...), sem acento nem caixa.
const GATILHOS_NOTA_EN: &[&[&str]] = &[
    &["note", "this"],
    &["save", "as", "a", "note"],
    &["save", "as", "note"],
    &["make", "a", "note"],
];

const GATILHOS_NOTA: &[&[&str]] = &[
    &["anota", "isso"],
    &["anote", "isso"],
    &["salva", "como", "nota"],
    &["salva", "como", "uma", "nota"],
    &["guarda", "como", "nota"],
    &["guarda", "como", "uma", "nota"],
];

/// O ditado termina com "anota isso", "salva como nota" ou "guarda como nota"? Devolve o texto
/// sem o gatilho. Só vale como as últimas palavras (pontuação final não conta) e com texto antes:
/// no meio da frase, ou sozinho, `None` e o ditado segue como sempre.
pub fn gatilho_nota(texto: &str, lingua: Lingua) -> Option<String> {
    let (fim, palavras) = palavras_do_fim(texto);
    let gatilhos = match lingua {
        Lingua::Pt => GATILHOS_NOTA,
        Lingua::En => GATILHOS_NOTA_EN,
    };
    let gatilho = gatilhos.iter().find(|g| {
        palavras.len() > g.len()
            && palavras[palavras.len() - g.len()..]
                .iter()
                .map(|(_, k)| k.as_str())
                .eq(g.iter().copied())
    })?;
    corpo_antes(fim, palavras[palavras.len() - gatilho.len()].0)
}

/// O texto sem a pontuação do fim e suas palavras (início em bytes, forma sem acento nem caixa).
fn palavras_do_fim(texto: &str) -> (&str, Vec<(usize, String)>) {
    let fim = texto.trim_end_matches(|c: char| {
        c.is_whitespace() || matches!(c, '.' | ',' | '!' | '?' | '…' | ';' | ':')
    });
    let palavras = fim
        .split_whitespace()
        .map(|p| {
            let inicio = p.as_ptr() as usize - fim.as_ptr() as usize;
            let k = minusculo_sem_acento(p.trim_matches(|c: char| !c.is_alphanumeric()));
            (inicio, k)
        })
        .collect();
    (fim, palavras)
}

/// O que veio antes do gatilho, sem a pontuação que o separava. `None` se não sobrou texto.
fn corpo_antes(fim: &str, inicio_gatilho: usize) -> Option<String> {
    let corpo = fim[..inicio_gatilho].trim_end_matches(|c: char| {
        c.is_whitespace() || matches!(c, ',' | ';' | ':' | '-' | '—' | '–')
    });
    (!corpo.trim().is_empty()).then(|| corpo.trim().to_string())
}

/// Aplica os comandos de voz. "envia" só conta como última frase isolada. Os dois que fazem
/// estrago ("apaga isso" e "envia") exigem frase própria: oração entre vírgulas e pergunta não
/// valem. Sem nenhum comando, o texto volta idêntico.
pub fn aplicar(texto: &str, lingua: Lingua) -> Resultado {
    let segs = segmentos(texto);
    let ultimo = segs.iter().rposition(|s| !s.nucleo.is_empty());
    let mut s = Saida {
        texto: String::with_capacity(texto.len()),
        piso: 0,
        inicios: Vec::new(),
        nova_frase: true,
    };
    let mut enviar = false;
    let mut apagou = false;
    let mut antes_isolado = true; // começo do texto, fim de frase ou outro comando

    for (i, seg) in segs.iter().enumerate() {
        let acao = comando(seg.nucleo, lingua).filter(|a| match a {
            Acao::Envia => Some(i) == ultimo && antes_isolado && !seg.sinais.contains('?'),
            Acao::Apaga => {
                antes_isolado
                    && (seg.forte() || Some(i) == ultimo)
                    && !seg.sinais.contains('?')
                    && (apagou || !s.inicios.is_empty())
            }
            // "um ponto, dois pontos, três pontos" é contagem
            Acao::Pontuacao(':') => {
                let conta = |k: Option<usize>| {
                    k.and_then(|k| segs.get(k))
                        .and_then(|x| x.nucleo.split_whitespace().last())
                        .is_some_and(|p| matches!(&*p.to_lowercase(), "ponto" | "pontos"))
                };
                // a resposta "Dois pontos." não pode engolir a interrogação
                let pergunta = i > 0 && segs[i - 1].sinais.contains(['?', '!']);
                !pergunta && !conta(i.checked_sub(1)) && !conta(Some(i + 1))
            }
            _ => true,
        });
        antes_isolado = acao.is_some() || seg.forte();

        match acao {
            None => {
                if !seg.nucleo.is_empty() {
                    s.marca();
                }
                s.texto.push_str(seg.inteiro);
                s.nova_frase |= seg.forte();
            }
            Some(Acao::Envia) => enviar = true,
            Some(Acao::Maiusculo) => {
                s.apara(&[',', ';', ':']);
                s.maiusculas();
                s.texto.push_str(seg.cauda);
                s.nova_frase |= seg.forte();
            }
            Some(Acao::Travessao) => {
                s.apara(&[',', ';', ':']);
                if !s.texto.is_empty() && !s.texto.ends_with(char::is_whitespace) {
                    s.texto.push(' ');
                }
                s.marca();
                s.texto.push('—');
                s.texto.push_str(seg.cauda);
                s.nova_frase = false;
            }
            Some(Acao::Apaga) => {
                apagou = true;
                if let Some(p) = s.inicios.pop() {
                    s.texto.truncate(p);
                }
                s.piso = s.piso.min(s.texto.len());
                s.apara(&[]);
                if Some(i) != ultimo && !s.texto.is_empty() && !s.em_linha_nova() {
                    s.texto.push_str(seg.cauda);
                }
                s.nova_frase = true;
            }
            Some(Acao::Pontuacao(c)) => {
                if !s.em_linha_nova() {
                    s.apara(&['.', ',', ';', ':', '!', '?', '…']);
                    if s.em_linha_nova() {
                        continue;
                    }
                    // “Vamos!” já fecha a frase
                    let citada = s.texto.strip_suffix(['"', '”', '’', ')']);
                    if !citada.is_some_and(|t| t.ends_with(c)) {
                        s.texto.push(c);
                    }
                    s.texto.push_str(seg.cauda);
                    s.nova_frase = !matches!(c, ',' | ':');
                }
            }
            Some(Acao::Quebra(q)) => {
                s.apara(&[',', ';', ':']);
                if q.len() == 2 {
                    while s.texto.ends_with('\n') {
                        s.texto.pop();
                    }
                }
                s.texto.push_str(q);
                s.piso = s.texto.len();
                s.nova_frase = true;
            }
            Some(Acao::Abre(c)) => {
                while s.texto.len() > s.piso && s.texto.ends_with(' ') {
                    s.texto.pop();
                }
                if !s.texto.is_empty() && !s.texto.ends_with(['\n', '(', '“']) {
                    s.texto.push(' ');
                }
                s.marca();
                s.texto.push(c);
            }
            Some(Acao::Fecha(c)) => {
                s.apara(&['.', ',', ';', ':']);
                s.texto.push(c);
                s.texto.push_str(seg.cauda);
                s.nova_frase = seg.forte();
            }
        }
    }
    if enviar {
        s.apara(&[]);
    }
    Resultado {
        texto: s.texto,
        enviar,
    }
}

fn comando(nucleo: &str, lingua: Lingua) -> Option<Acao> {
    if nucleo.len() > 100 {
        return None;
    }
    let k = chave(nucleo);
    tabela_texto(lingua)
        .iter()
        .find(|t| t.frases.iter().any(|f| chave(f) == k))
        .map(|t| t.acao)
}

/// A palavra encerra uma frase? Abreviatura de tratamento ("Dr.") não.
pub(crate) fn fecha_frase(palavra: &str) -> bool {
    let p = palavra.trim_end_matches(['"', '”', '’', ')']);
    p.ends_with(['.', '!', '?', '…']) && !abreviatura(p)
}

fn abreviatura(palavra: &str) -> bool {
    // ponytail: lista curta; abreviatura fora dela conta como fim de frase.
    let p = palavra.trim_start_matches(['"', '“', '(']);
    let baixa = p.strip_suffix('.').filter(|p| p.len() <= 5);
    baixa.map(str::to_lowercase).is_some_and(|p| {
        [
            "dr", "dra", "drs", "dras", "sr", "sra", "srs", "sras", "prof", "profa", "av", "eng",
            "exmo", "exma", "ilmo", "ilma",
        ]
        .contains(&p.as_str())
    })
}

/// Corta na pontuação seguida de espaço (ou fim) e na quebra de linha. "3.50", "15:30",
/// "site.com" e "Dr. Silva" ficam inteiros.
fn segmentos(texto: &str) -> Vec<Seg<'_>> {
    let sinal = |c: char| matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '…');
    let mut out = Vec::new();
    let mut inicio = 0;
    let mut palavra = 0;
    let mut pos = 0;
    while let Some(c) = texto[pos..].chars().next() {
        if !sinal(c) && c != '\n' {
            pos += c.len_utf8();
            if c.is_whitespace() {
                palavra = pos;
            }
            continue;
        }
        let mut fim_sinais = texto[pos..]
            .find(|c| !sinal(c))
            .map_or(texto.len(), |n| pos + n);
        // a aspa depois do ponto fica com a frase citada, que então não é comando
        let mut fim_nucleo = pos;
        while let Some(q) = texto[fim_sinais..]
            .chars()
            .next()
            .filter(|c| matches!(c, '"' | '”' | '’' | ')'))
        {
            fim_sinais += q.len_utf8();
            fim_nucleo = fim_sinais;
        }
        let resto = &texto[fim_sinais..];
        let cauda = resto.len() - resto.trim_start().len();
        let fim = fim_sinais + cauda;
        if (cauda > 0 || resto.is_empty()) && !abreviatura(&texto[palavra..fim_sinais]) {
            out.push(Seg {
                inteiro: &texto[inicio..fim],
                nucleo: texto[inicio..fim_nucleo].trim(),
                sinais: &texto[pos..fim_sinais],
                cauda: &texto[fim_sinais..fim],
            });
            inicio = fim;
        }
        if cauda > 0 {
            palavra = fim;
        }
        pos = fim;
    }
    if inicio < texto.len() {
        out.push(Seg {
            inteiro: &texto[inicio..],
            nucleo: texto[inicio..].trim(),
            sinais: "",
            cauda: "",
        });
    }
    out
}

#[cfg(test)]
mod testes {
    #[test]
    fn anota_isso_no_fim_vira_nota() {
        assert_eq!(
            gatilho_nota("Preciso ligar para o João amanhã, anota isso.", Lingua::Pt),
            Some("Preciso ligar para o João amanhã".into())
        );
        assert_eq!(
            gatilho_nota("comprar pão e leite salva como nota", Lingua::Pt),
            Some("comprar pão e leite".into())
        );
        assert_eq!(
            gatilho_nota("Reunião às três. Guarda como nota!", Lingua::Pt),
            Some("Reunião às três.".into())
        );
        assert_eq!(
            gatilho_nota("ideia para o vídeo, Anote isso", Lingua::Pt),
            Some("ideia para o vídeo".into())
        );
        assert_eq!(
            gatilho_nota("lembrar do dentista guarda como uma nota", Lingua::Pt),
            Some("lembrar do dentista".into())
        );
    }

    #[test]
    fn anota_isso_fora_do_fim_nao_dispara() {
        // no meio da frase
        assert_eq!(
            gatilho_nota("anota isso e depois me avisa", Lingua::Pt),
            None
        );
        assert_eq!(
            gatilho_nota("ele disse anota isso para o João e saiu", Lingua::Pt),
            None
        );
        assert_eq!(
            gatilho_nota("salva como nota o que eu disse ontem", Lingua::Pt),
            None
        );
        // frase quebrada ou parecida
        assert_eq!(gatilho_nota("anota isto", Lingua::Pt), None);
        assert_eq!(
            gatilho_nota("preciso salvar como notas fiscais", Lingua::Pt),
            None
        );
        assert_eq!(gatilho_nota("guarda como nota fiscal", Lingua::Pt), None);
        // só o gatilho: não há o que guardar
        assert_eq!(gatilho_nota("anota isso", Lingua::Pt), None);
        assert_eq!(gatilho_nota("  Salva como nota. ", Lingua::Pt), None);
        assert_eq!(gatilho_nota(", anota isso", Lingua::Pt), None);
        assert_eq!(gatilho_nota("", Lingua::Pt), None);
        // acento e texto longo em UTF-8 não quebram
        assert_eq!(
            gatilho_nota("açaí é bom ação anota isso", Lingua::Pt),
            Some("açaí é bom ação".into())
        );
    }

    use super::*;

    fn ap(t: &str) -> String {
        aplicar(t, Lingua::Pt).texto
    }

    #[test]
    fn nova_linha_com_virgulas_do_transcritor() {
        assert_eq!(ap("Oi, nova linha, tudo bem."), "Oi\ntudo bem.");
        assert_eq!(ap("Oi,\nnova linha,\ntudo"), "Oi\ntudo");
    }

    #[test]
    fn nova_linha_mantem_ponto_final() {
        assert_eq!(ap("Olá. Nova linha. Tudo bem."), "Olá.\nTudo bem.");
    }

    #[test]
    fn novo_paragrafo_e_dois_breaks() {
        assert_eq!(ap("Oi, novo parágrafo, tudo"), "Oi\n\ntudo");
    }

    #[test]
    fn ponto_final_nao_dobra_pontuacao() {
        assert_eq!(ap("Oi. Ponto final."), "Oi.");
        assert_eq!(ap("Oi, ponto final"), "Oi.");
        assert_eq!(ap("Oi Ponto Final!"), "Oi Ponto Final!");
    }

    #[test]
    fn virgula_troca_a_pontuacao_anterior() {
        assert_eq!(ap("Oi, vírgula, tudo"), "Oi, tudo");
    }

    #[test]
    fn interrogacao_exclamacao_e_dois_pontos() {
        assert_eq!(ap("Tudo bem. Ponto de interrogação."), "Tudo bem?");
        assert_eq!(ap("Uau, ponto de exclamação, legal"), "Uau! legal");
        assert_eq!(ap("Ele disse, dois pontos, oi"), "Ele disse: oi");
    }

    #[test]
    fn aspas_e_parenteses() {
        assert_eq!(
            ap("Ele disse, abre aspas, oi, fecha aspas."),
            "Ele disse, “oi”"
        );
        assert_eq!(
            ap("Oi, abre parênteses, teste, fecha parênteses."),
            "Oi, (teste)"
        );
    }

    #[test]
    fn apaga_isso_remove_frase_anterior() {
        assert_eq!(ap("Oi. Tchau. Apaga isso."), "Oi.");
        assert_eq!(ap("Oi. Tchau. Apaga isso. Fim"), "Oi. Fim");
        assert_eq!(ap("Oi. Apaga isso."), "");
        // entre vírgulas não é frase isolada: na dúvida, não apaga fala
        assert_eq!(ap("Oi, apaga isso."), "Oi, apaga isso.");
    }

    #[test]
    fn apaga_isso_sem_frase_anterior_nao_faz_nada() {
        assert_eq!(ap("Apaga isso."), "Apaga isso.");
    }

    #[test]
    fn envia_so_como_ultima_frase() {
        let r = aplicar("Oi tudo bem. Envia.", Lingua::Pt);
        assert_eq!(r.texto, "Oi tudo bem.");
        assert!(r.enviar);
        let r = aplicar("Oi. Enviar mensagem!", Lingua::Pt);
        assert_eq!(r.texto, "Oi.");
        assert!(r.enviar);
    }

    #[test]
    fn envia_no_meio_nao_vale() {
        let r = aplicar("Envia. Oi.", Lingua::Pt);
        assert_eq!(r.texto, "Envia. Oi.");
        assert!(!r.enviar);
    }

    #[test]
    fn uso_normal_nao_muda() {
        for t in [
            "O ponto final do ônibus fica longe.",
            "Ele envia a carta.",
            "Dois pontos de vantagem.",
            "A vírgula está errada.",
            "Lista dois pontos: maçã e pera.",
        ] {
            let r = aplicar(t, Lingua::Pt);
            assert_eq!(r.texto, t, "texto mudou: {t}");
            assert!(!r.enviar, "enviou: {t}");
        }
    }

    #[test]
    fn envia_nao_vale_com_texto_depois_na_mesma_frase() {
        let r = aplicar("Oi. Enviar mensagem e outras coisas.", Lingua::Pt);
        assert!(!r.enviar);
        assert_eq!(r.texto, "Oi. Enviar mensagem e outras coisas.");
    }

    #[test]
    fn envia_depois_de_virgula_nao_e_frase_isolada() {
        let r = aplicar("Mando isso, envia", Lingua::Pt);
        assert!(!r.enviar);
        assert_eq!(r.texto, "Mando isso, envia");
    }

    #[test]
    fn dois_comandos_seguidos() {
        assert_eq!(ap("Oi, nova linha, novo parágrafo, tudo"), "Oi\n\ntudo");
    }

    #[test]
    fn caixa_nao_importa() {
        assert_eq!(ap("Oi. PONTO FINAL."), "Oi.");
        assert_eq!(ap("Oi, NOVA LINHA, tudo"), "Oi\ntudo");
    }

    #[test]
    fn texto_sem_comando_fica_igual() {
        let t = "Vou ao mercado, depois volto; ok?";
        assert_eq!(ap(t), t);
    }

    #[test]
    fn texto_vazio_e_hostil_nao_panica() {
        assert_eq!(ap(""), "");
        assert_eq!(ap("ação 🙂, , ... ??? \n\n"), "ação 🙂, , ... ??? \n\n");
        let _ = ap("“, (, ”, \u{301}, apaga isso, apaga isso.");
    }
}

#[cfg(test)]
mod auditoria {
    use super::*;

    const NADA: &[&str] = &[
        "Esse é o ponto final do ônibus.",
        "Ele envia a carta.",
        "Ganhou por dois pontos de vantagem.",
        "A vírgula está errada.",
        "Não apaga isso.",
        "Por favor, não apaga isso, não.",
        "Apaga isso da lista.",
        "Vai lá, apaga isso, e volta.",
        "Ela gritou: apaga isso!",
        "Ela perguntou: apaga isso?",
        "Você viu o quadro? Apaga isso?",
        "Ela escreve, revisa, envia.",
        "O sistema processa; envia.",
        "Posso mandar? Envia?",
        "Envia. E depois me avisa.",
        "Ganhou um ponto, dois pontos, três pontos.",
        "Quantos pontos? Dois pontos.",
        "Quanto você fez? Dois pontos.",
        "Custa R$ 1.200,50 às 15:30 em site.com.br, Dr. Silva...",
        "Oi  ,  tudo \n\n bem ?!  ",
        "Quando for mandar, escreva enviar mensagem.",
        "Abre parênteses é um comando.",
        "Você envia?",
        "Envia!? Não sei.",
        "\"Envia.\"",
        "Ele disse: \"Apaga isso.\" E foi embora.",
        "Fiz um ponto. Dois pontos. Três pontos.",
        "Falei com a Dra. Envia.",
        "Ele fez um travessão na parede.",
        "O travessão do trem quebrou.",
        "Vou desfazer o pedido.",
        "Compramos uma nova lista de presentes.",
        "Tudo maiúsculo é mais fácil de ler.",
        "Ele apagou a última frase do livro.",
        "Quero um novo item na vitrine.",
        "Resume o relatório para mim, por favor.",
        "",
        "  ",
        "\n",
        "...",
        "👍🏽",
    ];

    #[test]
    fn nada_muda() {
        let mut erros = vec![];
        for t in NADA {
            let r = aplicar(t, Lingua::Pt);
            if r.texto != *t || r.enviar {
                erros.push(format!("{t:?} -> {r:?}"));
            }
        }
        assert!(erros.is_empty(), "{}", erros.join("\n"));
    }

    #[test]
    fn casos_adversariais() {
        let mut erros = vec![];
        for (t, quero, enviar) in [
            ("Oi. Ponto final.", "Oi.", false),
            ("Oi, ponto final.", "Oi.", false),
            ("Oi. Ponto final. Tudo bem.", "Oi. Tudo bem.", false),
            ("Oi, vírgula, tudo bem.", "Oi, tudo bem.", false),
            ("Oi. Vírgula. tudo bem.", "Oi, tudo bem.", false),
            (
                "Que dia é hoje. Ponto de interrogação.",
                "Que dia é hoje?",
                false,
            ),
            (
                "Que dia é hoje? Ponto de interrogação.",
                "Que dia é hoje?",
                false,
            ),
            ("Que legal... PONTO DE EXCLAMAÇÃO!", "Que legal!", false),
            (
                "A lista, dois pontos, arroz e feijão.",
                "A lista: arroz e feijão.",
                false,
            ),
            ("Oi. Nova linha. Tudo bem.", "Oi.\nTudo bem.", false),
            ("Oi, nova linha, tudo bem.", "Oi\ntudo bem.", false),
            ("Oi. Novo parágrafo. Tudo bem.", "Oi.\n\nTudo bem.", false),
            ("Nova linha.", "\n", false),
            ("Oi. Nova linha. Nova linha. Tchau.", "Oi.\n\nTchau.", false),
            ("Oi. Nova linha. Ponto final.", "Oi.\n", false),
            (
                "Ele disse, abre aspas, oi, fecha aspas.",
                "Ele disse, “oi”",
                false,
            ),
            (
                "Veja, abre parênteses, anexo um, fecha parênteses, e responda.",
                "Veja, (anexo um) e responda.",
                false,
            ),
            (
                "Custa 3,50. Apaga isso. Custa 1.200.",
                "Custa 1.200.",
                false,
            ),
            (
                "Oi, tudo bem. Comprei pão, leite e ovos. Apaga isso. Tchau.",
                "Oi, tudo bem. Tchau.",
                false,
            ),
            (
                "Linha um. Nova linha. Linha dois. Apaga isso.",
                "Linha um.\n",
                false,
            ),
            (
                "Linha um. Nova linha. Apaga isso. Linha dois.",
                "Linha dois.",
                false,
            ),
            ("Apaga isso.", "Apaga isso.", false),
            ("Apaga isso. Oi.", "Apaga isso. Oi.", false),
            ("Um. Dois. Apaga isso. Apaga isso. Três.", "Três.", false),
            (
                "Um. Dois. Apaga isso, apaga isso.",
                "Um. Dois. Apaga isso, apaga isso.",
                false,
            ),
            ("O Dr. Silva chegou. Apaga isso.", "", false),
            (
                "Oi. O Sr. Silva e a Sra. Ana pagaram R$ 3.50. Apaga isso.",
                "Oi.",
                false,
            ),
            ("Envia.", "", true),
            ("Te vejo amanhã. Envia.", "Te vejo amanhã.", true),
            ("Te vejo amanhã. Enviar mensagem!", "Te vejo amanhã.", true),
            ("Te vejo amanhã? envia", "Te vejo amanhã?", true),
            ("Oi. Envia. Apaga isso.", "Oi.", false),
            ("Oi. Nova linha. Envia.", "Oi.\n", true),
            (
                "👍🏽. Ponto final. Ac\u{327}a\u{303}o.",
                "👍🏽. Ac\u{327}a\u{303}o.",
                false,
            ),
            (
                "Oi. \"Apaga isso.\" Ponto final.",
                "Oi. \"Apaga isso.\"",
                false,
            ),
            (
                "Às 15:30, vírgula, custa 1,5.",
                "Às 15:30, custa 1,5.",
                false,
            ),
        ] {
            let r = aplicar(t, Lingua::Pt);
            if r.texto != quero || r.enviar != enviar {
                erros.push(format!("{t:?}: {r:?} != {quero:?}"));
            }
        }
        assert!(erros.is_empty(), "{}", erros.join("\n"));
    }

    #[test]
    fn gerados() {
        let p = [
            "fala",
            "Casa 1.5",
            "é",
            "e\u{301}",
            "👍🏽",
            "İ",
            "\0",
            "nova linha",
            "Ponto final",
            "vírgula",
            "abre aspas",
            "fecha aspas",
            "envia",
            "dois pontos",
            "Novo parágrafo",
            "travessão",
            "novo item",
        ];
        let sep = [". ", ", ", " ", "\n", "? ", "... ", ".", ""];
        let mut x = 7u64;
        let mut n = || {
            x = x
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (x >> 33) as usize
        };
        for i in 0..5000 {
            let mut t = String::new();
            for _ in 0..i % 30 {
                t += p[n() % p.len()];
                t += sep[n() % sep.len()];
            }
            let r = aplicar(&t, Lingua::Pt);
            // sem "apaga isso", nenhuma fala some
            for m in ["fala", "Casa 1.5", "👍", "İ", "e\u{301}"] {
                assert_eq!(
                    r.texto.matches(m).count(),
                    t.matches(m).count(),
                    "{t:?} -> {r:?}"
                );
            }
            for s in [",,", ",.", "\n.", "\n,"] {
                assert!(!r.texto.contains(s) || t.contains(s), "{t:?} -> {r:?}");
            }
            let com = aplicar(&format!("Começo. {t}. Apaga isso."), Lingua::Pt);
            assert!(com.texto.len() <= t.len() + 40);
        }
    }

    #[test]
    fn cem_mil_caracteres() {
        let t0 = std::time::Instant::now();
        for u in [
            "a",
            "é",
            ".",
            ", ",
            "\n",
            "Nova linha. ",
            "Apaga isso. ",
            "Oi. Apaga isso. ",
            "Oi, vírgula, ",
            "abre aspas, ",
        ] {
            aplicar(&u.repeat(100_000 / u.len()), Lingua::Pt);
        }
        let mut t = "Oi. ".repeat(20_000);
        t += &"Apaga isso. ".repeat(19_999);
        assert_eq!(aplicar(&t, Lingua::Pt).texto, "Oi.");
        assert!(t0.elapsed().as_secs() < 20, "{:?}", t0.elapsed());
    }
}

#[cfg(test)]
mod voz {
    use super::*;

    fn ap(t: &str) -> String {
        aplicar(t, Lingua::Pt).texto
    }

    #[test]
    fn travessao_no_meio_e_no_fim() {
        assert_eq!(
            ap("Ele falou, travessão, oi, tudo bem."),
            "Ele falou — oi, tudo bem."
        );
        assert_eq!(ap("Oi, travessão"), "Oi —");
        assert_eq!(ap("Oi. Travessão. Tudo bem."), "Oi. — Tudo bem.");
    }

    #[test]
    fn nova_lista_e_novo_item_viram_marcador() {
        assert_eq!(
            ap("Compras. Nova lista. Pão. Novo item. Leite."),
            "Compras.\n- Pão.\n- Leite."
        );
        assert_eq!(ap("Lista, nova lista, arroz"), "Lista\n- arroz");
    }

    #[test]
    fn tudo_maiusculo_vale_para_o_que_ja_foi_ditado() {
        assert_eq!(ap("Oi, bom dia, tudo maiúsculo."), "OI, BOM DIA");
        assert_eq!(ap("Oi. Tchau. Tudo maiúsculo. Fim."), "OI. TCHAU. Fim.");
        assert_eq!(ap("Ação. Tudo maiúsculo."), "AÇÃO.");
    }

    #[test]
    fn tudo_maiusculo_mantem_as_frases_para_apagar() {
        // "ﬁ" (uma letra) vira "FI" (duas): as posições guardadas têm de acompanhar
        assert_eq!(ap("ﬁlme. Tudo maiúsculo. Tchau. Apaga isso."), "FILME.");
        assert_eq!(
            ap("Oi. Tudo maiúsculo. Tchau. Apaga isso. Fim."),
            "OI. Fim."
        );
    }

    #[test]
    fn apaga_a_ultima_frase_e_o_mesmo_que_apaga_isso() {
        assert_eq!(ap("Oi. Tchau. Apaga a última frase."), "Oi.");
        assert_eq!(ap("Oi. Tchau. Apaga isso."), "Oi.");
    }

    #[test]
    fn frases_do_uso_normal_nao_disparam_os_novos() {
        for t in [
            "Ele fez um travessão na parede.",
            "O travessão do trem quebrou.",
            "Vou desfazer o pedido.",
            "Compramos uma nova lista de presentes.",
            "Tudo maiúsculo é mais fácil de ler.",
            "Ele apagou a última frase do livro.",
            "Ele disse, travessão de ferro, tudo.",
        ] {
            assert_eq!(ap(t), t, "texto mudou: {t}");
        }
    }

    #[test]
    fn intencao_so_com_a_fala_inteira() {
        assert_eq!(intencao("desfaz", Lingua::Pt), Some(Intencao::Desfazer));
        assert_eq!(intencao("Desfaz.", Lingua::Pt), Some(Intencao::Desfazer));
        assert_eq!(
            intencao("Lê de novo!", Lingua::Pt),
            Some(Intencao::LeDeNovo)
        );
        assert_eq!(intencao("le de novo", Lingua::Pt), Some(Intencao::LeDeNovo));
        assert_eq!(
            intencao("Para de ler.", Lingua::Pt),
            Some(Intencao::ParaDeLer)
        );
        assert_eq!(
            intencao("mais rápido", Lingua::Pt),
            Some(Intencao::MaisRapido)
        );
        assert_eq!(
            intencao("  MAIS   DEVAGAR  ", Lingua::Pt),
            Some(Intencao::MaisDevagar)
        );
        assert_eq!(intencao("Lê isso.", Lingua::Pt), Some(Intencao::LerSelecao));
        assert_eq!(
            intencao("leia isto", Lingua::Pt),
            Some(Intencao::LerSelecao)
        );
    }

    #[test]
    fn trava_por_tarefa() {
        use crate::trava::{conferir_com, Motivo};
        let ok = |t: Tarefa, o: &str, r: &str| conferir_com(o, r, &[], t.regras());
        // Reescrever não pode perder nem inventar número.
        assert_eq!(
            ok(Tarefa::Formal, "o prazo é 10 dias", "O prazo é curto."),
            Err(Motivo::NumeroPerdido)
        );
        // Resumo perde número de propósito, mas não inventa.
        assert_eq!(
            ok(
                Tarefa::Resumir,
                "Vendemos 10 carros e 3 motos em 2025.",
                "As vendas foram boas."
            ),
            Ok(())
        );
        assert_eq!(
            ok(Tarefa::Resumir, "Vendemos carros.", "Vendemos 40 carros."),
            Err(Motivo::NumeroInventado)
        );
        // Resposta de e-mail abre com "Claro" e não repete os números do e-mail.
        assert_eq!(
            ok(
                Tarefa::ResponderEmail,
                "Você pode vir à reunião das 15h no dia 3?",
                "Claro, estarei lá. Obrigado pelo convite."
            ),
            Ok(())
        );
        // Explicação é lida em voz: só não pode vir vazia.
        assert_eq!(
            ok(
                Tarefa::Explicar,
                "O PIB caiu 2%.",
                "Claro! Quer dizer que a economia encolheu em 1 ano."
            ),
            Ok(())
        );
        assert_eq!(ok(Tarefa::Explicar, "oi", "  "), Err(Motivo::Vazio));
        // Tradução: número por extenso vira inglês.
        assert_eq!(
            ok(
                Tarefa::Traduzir(Destino::Ingles),
                "Comprei três maçãs.",
                "I bought three apples."
            ),
            Ok(())
        );
    }

    // a trava não pode recusar tradução certa por causa de separador de número.
    #[test]
    fn trava_aceita_traducao_pt_para_en() {
        use crate::trava::{conferir_com, Motivo};
        let r = Tarefa::Traduzir(Destino::Ingles).regras();
        for (o, t) in [
            ("amanhã eu chego às dez", "Tomorrow I arrive at ten"),
            ("custa 1.000 reais", "It costs 1,000 reais"),
            ("subiu 5,5% hoje", "It rose 5.5% today"),
            ("reunião dia 04/12 às 10h30", "Meeting on 12/04 at 10:30"),
        ] {
            assert_eq!(conferir_com(o, t, &[], r), Ok(()), "{o:?} -> {t:?}");
        }
        assert_eq!(
            conferir_com(
                "amanhã eu chego às dez",
                "Claro! Aqui está a tradução: Tomorrow I arrive at ten",
                &[],
                r
            ),
            Err(Motivo::Conversa)
        );
        // as outras tarefas continuam conferindo número inventado
        assert_eq!(
            conferir_com(
                "Vendemos carros.",
                "Vendemos 40 carros.",
                &[],
                Tarefa::Resumir.regras()
            ),
            Err(Motivo::NumeroInventado)
        );
    }

    #[test]
    fn intencao_nao_pega_frase_dentro_de_outra() {
        for t in [
            "Ele desfaz o pedido.",
            "Eu li de novo o livro.",
            "Oi, desfaz",
            "Mais rápido o trem chegou.",
            "Não quero que você para de ler isso.",
            "deixa formal o texto da reunião",
            "",
            "...",
        ] {
            assert_eq!(intencao(t, Lingua::Pt), None, "pegou: {t:?}");
        }
    }

    #[test]
    fn intencao_ia_mapeia_as_tarefas() {
        assert_eq!(
            intencao("deixa formal", Lingua::Pt),
            Some(Intencao::Ia(Tarefa::Formal))
        );
        assert_eq!(
            intencao("Deixa informal.", Lingua::Pt),
            Some(Intencao::Ia(Tarefa::Informal))
        );
        assert_eq!(
            intencao("resume", Lingua::Pt),
            Some(Intencao::Ia(Tarefa::Resumir))
        );
        assert_eq!(
            intencao("Traduz para o inglês", Lingua::Pt),
            Some(Intencao::Ia(Tarefa::Traduzir(Destino::Ingles)))
        );
        assert_eq!(
            intencao("corrige a gramática", Lingua::Pt),
            Some(Intencao::Ia(Tarefa::CorrigirGramatica))
        );
        assert_eq!(
            intencao("transforma em lista", Lingua::Pt),
            Some(Intencao::Ia(Tarefa::EmLista))
        );
        assert_eq!(
            intencao("responde a este e-mail", Lingua::Pt),
            Some(Intencao::Ia(Tarefa::ResponderEmail))
        );
        assert_eq!(
            intencao("Explica isso.", Lingua::Pt),
            Some(Intencao::Ia(Tarefa::Explicar))
        );
        assert!(Intencao::Ia(Tarefa::Formal).precisa_ia());
        assert!(!Intencao::Desfazer.precisa_ia());
    }

    #[test]
    fn catalogo_bate_com_o_que_e_reconhecido() {
        let cat = catalogo(Lingua::Pt);
        let mut ids: Vec<&str> = cat.iter().map(|c| c.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), cat.len(), "id repetido no catálogo");
        for c in &cat {
            match c.categoria {
                Categoria::Ia => {
                    let i = intencao(c.frase, Lingua::Pt).unwrap_or_else(|| panic!("{}", c.id));
                    assert_eq!(i.precisa_ia(), c.precisa_ia, "{}", c.id);
                }
                Categoria::Leitura => assert!(intencao(c.frase, Lingua::Pt).is_some(), "{}", c.id),
                _ if matches!(c.id, "desfazer" | "cola" | "descarta") => {
                    assert!(!c.precisa_ia, "{}", c.id);
                    assert!(intencao(c.frase, Lingua::Pt).is_some(), "{}", c.id)
                }
                _ => {
                    assert!(!c.precisa_ia, "{}", c.id);
                    assert!(
                        comando(c.frase, Lingua::Pt).is_some(),
                        "{}: {}",
                        c.id,
                        c.frase
                    );
                }
            }
        }
    }

    #[test]
    fn toda_tarefa_de_ia_esta_no_catalogo() {
        let tarefas = [
            Tarefa::Formal,
            Tarefa::Informal,
            Tarefa::Resumir,
            Tarefa::Traduzir(Destino::Ingles),
            Tarefa::CorrigirGramatica,
            Tarefa::EmLista,
            Tarefa::ResponderEmail,
            Tarefa::Explicar,
        ];
        for t in tarefas {
            assert!(
                INTENTOS.iter().any(|i| i.intencao == Intencao::Ia(t)),
                "{t:?} sem frase falada"
            );
            // a instrução manda fazer a tarefa, sem sermão nem recusa
            let i = t.instrucao(Lingua::Pt).to_lowercase();
            for proibido in ["não posso", "desculp", "recuso", "não devo", "cuidado"] {
                assert!(!i.contains(proibido), "{t:?}: {proibido}");
            }
        }
        assert_eq!(
            catalogo(Lingua::Pt).iter().filter(|c| c.precisa_ia).count(),
            8
        );
    }

    // ouvir antes de enviar e ouvir depois.
    #[test]
    fn intencoes_de_ouvir_e_de_pilula() {
        assert_eq!(
            intencao("Lê o que eu escrevi.", Lingua::Pt),
            Some(Intencao::LerUltimo)
        );
        assert_eq!(
            intencao("guarda para ouvir depois", Lingua::Pt),
            Some(Intencao::OuvirDepois)
        );
        assert_eq!(intencao("Cola!", Lingua::Pt), Some(Intencao::Colar));
        assert_eq!(intencao("descarta", Lingua::Pt), Some(Intencao::Descartar));
        // frase que só contém a palavra não é comando
        assert_eq!(intencao("cola isso no e-mail", Lingua::Pt), None);
        assert_eq!(intencao("não descarta essa ideia", Lingua::Pt), None);
    }

    #[test]
    fn categorias_tem_nome_estavel() {
        assert_eq!(Categoria::Ia.nome(), "ia");
        assert_eq!(Categoria::Formatacao.nome(), "formatacao");
    }

    #[test]
    fn caixa_alta_repetida_nao_estoura() {
        let mut t = "Oi. ".repeat(2000);
        for _ in 0..30 {
            t += "Tudo maiúsculo. Tchau. ";
        }
        t += "Apaga isso.";
        let r = ap(&t);
        assert!(
            r.ends_with("TCHAU."),
            "{}",
            &r[r.len().saturating_sub(40)..]
        );
    }
}

#[cfg(test)]
mod ingles {
    use super::*;

    fn en(t: &str) -> Resultado {
        aplicar(t, Lingua::En)
    }

    #[test]
    fn pontuacao_e_quebra_em_ingles() {
        assert_eq!(
            en("Hello, comma, how are you, question mark.").texto,
            "Hello, how are you?"
        );
        assert_eq!(
            en("It works, period. New line. Next.").texto,
            "It works.\nNext."
        );
        assert_eq!(en("Great, exclamation mark.").texto, "Great!");
        assert_eq!(en("Dear Ana, colon. Hi.").texto, "Dear Ana: Hi.");
        assert_eq!(en("Call me, full stop.").texto, "Call me.");
    }

    #[test]
    fn apagar_e_enviar_em_ingles() {
        assert_eq!(
            en("First one. Second one. Delete that.").texto,
            "First one."
        );
        assert_eq!(
            en("Meet at noon. Scratch that. See you at one.").texto,
            "See you at one."
        );
        let r = en("Running late. Send.");
        assert!(r.enviar && r.texto == "Running late.");
        // "send" no meio da frase não é comando
        let r = en("Please send the file to Ana.");
        assert!(!r.enviar && r.texto == "Please send the file to Ana.");
    }

    #[test]
    fn palavra_comum_em_ingles_nao_dispara() {
        for t in [
            "The period of time was long.",
            "She asked a question mark was missing.",
            "I will send it tomorrow.",
            "Open the quote in the new line editor.",
        ] {
            assert_eq!(en(t).texto, t, "{t}");
        }
    }

    #[test]
    fn so_vale_no_idioma_escolhido() {
        // português no ditado em inglês e inglês no ditado em português não fazem nada
        assert_eq!(
            en("Oi, vírgula, tudo bem, ponto de interrogação.").texto,
            "Oi, vírgula, tudo bem, ponto de interrogação."
        );
        assert_eq!(
            aplicar("Hello, comma, how are you.", Lingua::Pt).texto,
            "Hello, comma, how are you."
        );
        assert!(!aplicar("Done. Send.", Lingua::Pt).enviar);
        assert_eq!(intencao("undo", Lingua::Pt), None);
        assert_eq!(intencao("desfaz", Lingua::En), None);
    }

    #[test]
    fn intencoes_em_ingles() {
        assert_eq!(intencao("Undo.", Lingua::En), Some(Intencao::Desfazer));
        assert_eq!(
            intencao("read this", Lingua::En),
            Some(Intencao::LerSelecao)
        );
        assert_eq!(
            intencao("Stop reading!", Lingua::En),
            Some(Intencao::ParaDeLer)
        );
        assert_eq!(intencao("faster", Lingua::En), Some(Intencao::MaisRapido));
        assert_eq!(
            intencao("Make it formal", Lingua::En),
            Some(Intencao::Ia(Tarefa::Formal))
        );
        assert_eq!(
            intencao("summarize", Lingua::En),
            Some(Intencao::Ia(Tarefa::Resumir))
        );
        assert_eq!(
            intencao("reply to this email", Lingua::En),
            Some(Intencao::Ia(Tarefa::ResponderEmail))
        );
        // frase dentro de outra fala não conta
        assert_eq!(intencao("please read this to me later", Lingua::En), None);
        assert_eq!(
            intencao("undo the last change in the file", Lingua::En),
            None
        );
    }

    #[test]
    fn nota_em_ingles() {
        assert_eq!(
            gatilho_nota("Call the dentist tomorrow, note this.", Lingua::En),
            Some("Call the dentist tomorrow".into())
        );
        assert_eq!(
            gatilho_nota("Buy bread and milk save as a note", Lingua::En),
            Some("Buy bread and milk".into())
        );
        // no meio, sozinho ou na outra língua: não é gatilho
        assert_eq!(gatilho_nota("Note this and then call me", Lingua::En), None);
        assert_eq!(gatilho_nota("note this", Lingua::En), None);
        assert_eq!(gatilho_nota("Buy milk, anota isso", Lingua::En), None);
        assert_eq!(gatilho_nota("Buy milk, note this", Lingua::Pt), None);
    }

    #[test]
    fn todo_exemplo_do_catalogo_em_ingles_vale() {
        for c in catalogo(Lingua::En) {
            let vale =
                comando(c.frase, Lingua::En).is_some() || intencao(c.frase, Lingua::En).is_some();
            assert!(vale, "{}: {}", c.id, c.frase);
        }
        let ids = |l| catalogo(l).iter().map(|c| c.id).collect::<Vec<_>>();
        // o inglês tem tudo do português
        let ordenado = |l| {
            let mut v = ids(l);
            v.sort_unstable();
            v
        };
        assert_eq!(ordenado(Lingua::Pt), ordenado(Lingua::En));
    }

    #[test]
    fn instrucoes_mantem_o_idioma() {
        for l in [Lingua::Pt, Lingua::En] {
            for t in [
                Tarefa::Formal,
                Tarefa::Informal,
                Tarefa::CorrigirGramatica,
                Tarefa::EmLista,
            ] {
                let i = t.instrucao(l).to_lowercase();
                assert!(i.contains("idioma") || i.contains("language"), "{i}");
            }
        }
    }

    #[test]
    fn traduz_para_cada_idioma_com_selecao() {
        let pt = |t: &str| intencao(t, Lingua::Pt);
        let tr = |d| Some(Intencao::Ia(Tarefa::Traduzir(d)));
        assert_eq!(pt("traduz para o inglês"), tr(Destino::Ingles));
        assert_eq!(pt("Traduz para o espanhol."), tr(Destino::Espanhol));
        assert_eq!(pt("traduz pro francês"), tr(Destino::Frances));
        assert_eq!(pt("traduza para o alemão"), tr(Destino::Alemao));
        assert_eq!(pt("traduz para o italiano"), tr(Destino::Italiano));
        assert_eq!(pt("traduz para o português"), tr(Destino::Portugues));
        assert_eq!(pt("traduz pra inglês"), tr(Destino::Ingles));
        let en = |t: &str| intencao(t, Lingua::En);
        assert_eq!(en("translate to Spanish"), tr(Destino::Espanhol));
        assert_eq!(en("Translate into German."), tr(Destino::Alemao));
        assert_eq!(en("translate to French"), tr(Destino::Frances));
        assert_eq!(en("translate to Italian"), tr(Destino::Italiano));
        assert_eq!(en("translate to Portuguese"), tr(Destino::Portugues));
        assert_eq!(en("translate to English"), tr(Destino::Ingles));
        // não é pedido
        assert_eq!(pt("traduz para o klingon"), None);
        assert_eq!(pt("traduz para o inglês o contrato"), None);
        assert_eq!(pt("ele pediu para traduzir para o inglês"), None);
        assert_eq!(pt("traduz"), None);
        assert_eq!(en("translate to Klingon"), None);
        // cada língua só reconhece a sua
        assert_eq!(en("traduz para o inglês"), None);
    }

    #[test]
    fn instrucao_de_traducao_nomeia_o_idioma() {
        let pt = Tarefa::Traduzir(Destino::Espanhol).instrucao(Lingua::Pt);
        assert_eq!(
            pt,
            "Traduza o texto para o espanhol, mantendo o sentido e os números."
        );
        let en = Tarefa::Traduzir(Destino::Alemao).instrucao(Lingua::En);
        assert!(en.contains("German"), "{en}");
        for d in Destino::TODOS {
            assert_eq!(Destino::de_codigo(d.codigo()), Some(d));
            assert!(!Tarefa::Traduzir(d).instrucao(Lingua::Pt).is_empty());
        }
        assert_eq!(Destino::de_codigo(""), None);
        assert_eq!(Destino::de_codigo("tlh"), None);
    }

    #[test]
    fn traducao_no_fim_do_ditado() {
        let pt = |t: &str| gatilho_traducao(t, Lingua::Pt);
        assert_eq!(
            pt("Amanhã eu chego às dez, traduz para o inglês."),
            Some(("Amanhã eu chego às dez".into(), Destino::Ingles))
        );
        assert_eq!(
            pt("Obrigado pela ajuda. Traduza pro francês!"),
            Some(("Obrigado pela ajuda.".into(), Destino::Frances))
        );
        assert_eq!(
            pt("bom dia a todos traduz para o alemão"),
            Some(("bom dia a todos".into(), Destino::Alemao))
        );
        assert_eq!(
            pt("vamos almoçar traduz para o espanhol"),
            Some(("vamos almoçar".into(), Destino::Espanhol))
        );
        assert_eq!(
            pt("até logo, traduz para o italiano"),
            Some(("até logo".into(), Destino::Italiano))
        );
        assert_eq!(
            pt("até logo traduz para o português"),
            Some(("até logo".into(), Destino::Portugues))
        );
        let en = |t: &str| gatilho_traducao(t, Lingua::En);
        assert_eq!(
            en("See you tomorrow, translate to Spanish."),
            Some(("See you tomorrow".into(), Destino::Espanhol))
        );
        assert_eq!(
            en("Thanks a lot translate into German"),
            Some(("Thanks a lot".into(), Destino::Alemao))
        );
    }

    #[test]
    fn traducao_no_fim_nao_pega_o_que_nao_e_pedido() {
        for t in [
            "ele me pediu para traduzir para o inglês ontem",
            "ele pediu para traduzir para o inglês",
            "traduz para o inglês",
            "  Traduz para o inglês. ",
            ", traduz para o inglês",
            "bom dia traduz para o klingon",
            "traduz para o inglês e depois me avisa",
            "bom dia",
            "",
        ] {
            assert_eq!(gatilho_traducao(t, Lingua::Pt), None, "pegou: {t:?}");
        }
        assert_eq!(
            gatilho_traducao("hi translate to Klingon", Lingua::En),
            None
        );
        assert_eq!(
            gatilho_traducao("bom dia traduz para o inglês", Lingua::En),
            None
        );
        // "anota isso" continua como era
        assert_eq!(
            gatilho_nota("lembrar do dentista, anota isso", Lingua::Pt),
            Some("lembrar do dentista".into())
        );
    }
}
