//! Regras de texto da Lalia. Puro: sem Tauri, rede, relógio ou estado global.
pub mod agente; //
mod agente_en; //
pub mod ativacao; //
pub mod busca_web; //
pub mod comandos;
pub mod conversa;
pub mod dicionario;
pub mod livro;
pub mod normalizador;
pub mod revisao; //
pub mod snippets;
pub mod trava;

/// O idioma em que os comandos de voz são reconhecidos e as falas da Lalia são ditas. Só
/// português e inglês têm comandos e falas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lingua {
    #[default]
    Pt,
    En,
}

impl Lingua {
    /// De um código de idioma ("pt-BR", "en_US"...). `None` para "auto" e idiomas sem comandos.
    pub fn de_codigo(codigo: &str) -> Option<Lingua> {
        match codigo
            .split(['-', '_'])
            .next()?
            .to_ascii_lowercase()
            .as_str()
        {
            "pt" => Some(Lingua::Pt),
            "en" => Some(Lingua::En),
            _ => None,
        }
    }

    /// O idioma de um texto, pelas palavras mais comuns de cada língua. `None` quando o texto é
    /// curto demais ou as duas empatam: quem chama usa o idioma do usuário.
    pub fn do_texto(texto: &str) -> Option<Lingua> {
        // Sem as palavras iguais nas duas ("a", "as", "no", "me", "se").
        const PT: &[&str] = &[
            "de", "que", "o", "os", "e", "um", "uma", "para", "com", "nao", "em", "do", "da",
            "por", "mais", "mas", "foi", "ele", "ela", "eu", "voce", "isso", "esta", "sao", "como",
            "muito", "dos", "das", "na", "ao", "ja", "tem", "meu", "minha",
        ];
        const EN: &[&str] = &[
            "the", "and", "of", "to", "in", "is", "that", "it", "for", "with", "was", "you", "are",
            "this", "have", "not", "but", "he", "she", "they", "we", "at", "be", "your", "my",
            "his", "her", "from", "will", "would", "what", "there", "has", "had",
        ];
        let (mut pt, mut en) = (0, 0);
        for w in texto
            .split(|c: char| !c.is_alphabetic())
            .filter(|w| !w.is_empty() && w.len() <= 8)
        {
            let w = crate::trava::minusculo_sem_acento(w);
            pt += usize::from(PT.contains(&w.as_str()));
            en += usize::from(EN.contains(&w.as_str()));
        }
        match (pt, en) {
            (p, e) if p >= 2 && p > e => Some(Lingua::Pt),
            (p, e) if e >= 2 && e > p => Some(Lingua::En),
            _ => None,
        }
    }

    /// O código curto ("pt", "en"), o mesmo das traduções.
    pub fn codigo(self) -> &'static str {
        match self {
            Lingua::Pt => "pt",
            Lingua::En => "en",
        }
    }
}

#[cfg(test)]
mod testes_lingua {
    use super::Lingua;

    #[test]
    fn codigo_de_idioma_vira_lingua() {
        assert_eq!(Lingua::de_codigo("pt-BR"), Some(Lingua::Pt));
        assert_eq!(Lingua::de_codigo("EN_us"), Some(Lingua::En));
        assert_eq!(Lingua::de_codigo("auto"), None);
        assert_eq!(Lingua::de_codigo("es"), None);
        assert_eq!(Lingua::de_codigo(""), None);
        assert_eq!(Lingua::En.codigo(), "en");
    }

    #[test]
    fn idioma_do_texto() {
        assert_eq!(
            Lingua::do_texto("Eu não sei o que fazer com isso, mas vou tentar."),
            Some(Lingua::Pt)
        );
        assert_eq!(
            Lingua::do_texto("I think that the meeting was moved to Friday, but it is not sure."),
            Some(Lingua::En)
        );
        // curto demais, número, mistura sem maioria
        assert_eq!(Lingua::do_texto("Olá"), None);
        assert_eq!(Lingua::do_texto("12345"), None);
        assert_eq!(Lingua::do_texto(""), None);
        // citação em inglês dentro de texto em português: vale o português
        assert_eq!(
            Lingua::do_texto(
                "O título do livro é The Old Man and the Sea, que eu li para a escola."
            ),
            Some(Lingua::Pt)
        );
    }
}
