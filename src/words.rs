//! What the plugin says, in the window's language: English, or Russian.

/// The language a call is answered in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Words {
    English,
    Russian,
}

impl Words {
    /// The language kilna names, or English when it names none the plugin
    /// speaks.
    pub fn of(language: Option<&str>) -> Self {
        match language {
            Some(tag) if tag.starts_with("ru") => Self::Russian,
            _ => Self::English,
        }
    }

    pub fn not_installed(self, looked: &str) -> String {
        match self {
            Self::English => format!(
                "MEGAcmd is not installed here: no client at {looked}. Install it from mega.io/cmd, or set its folder in the plugin's settings."
            ),
            Self::Russian => format!(
                "MEGAcmd здесь не установлен: клиента нет ни в одном из мест: {looked}. Установите его с mega.io/cmd или укажите его папку в настройках плагина."
            ),
        }
    }

    pub fn not_logged_in(self) -> String {
        match self {
            Self::English => {
                "MEGAcmd is not logged in. Log in once with mega-login, and the plugin uses that session.".into()
            }
            Self::Russian => {
                "MEGAcmd не выполнил вход. Войдите один раз командой mega-login, и плагин будет пользоваться этим входом.".into()
            }
        }
    }

    pub fn failed(self, what: &str, reason: &str) -> String {
        match self {
            Self::English => format!("MEGA could not {what}: {reason}"),
            Self::Russian => format!("MEGA не смогла {what}: {reason}"),
        }
    }

    /// What a step is, for a failure: `send`, `bring back`, and so on.
    pub fn step(self, command: &str) -> &'static str {
        match (self, command) {
            (Self::English, "put") => "send the file",
            (Self::English, "get") => "bring the file back",
            (Self::English, "list") => "list the folder",
            (Self::English, "stat") => "find the file",
            (Self::English, "remove") => "move the file to its rubbish bin",
            (Self::English, "picture") => "give the file's picture",
            (Self::English, "move") => "move the file",
            (Self::English, "prune") => "take the empty folder away",
            (Self::English, _) => "make the folder",
            (Self::Russian, "put") => "отправить файл",
            (Self::Russian, "get") => "вернуть файл",
            (Self::Russian, "list") => "прочитать папку",
            (Self::Russian, "stat") => "найти файл",
            (Self::Russian, "remove") => "убрать файл в корзину",
            (Self::Russian, "picture") => "отдать картинку файла",
            (Self::Russian, "move") => "перенести файл",
            (Self::Russian, "prune") => "убрать пустую папку",
            (Self::Russian, _) => "создать папку",
        }
    }

    pub fn unknown(self, command: &str) -> String {
        match self {
            Self::English => format!(
                "This storage plugin is asked put, get, list, stat, remove, cancel, picture, move or prune, not {command}."
            ),
            Self::Russian => format!(
                "Этот плагин хранилища отвечает на put, get, list, stat, remove, cancel, picture, move и prune, а не на {command}."
            ),
        }
    }

    pub fn bad_subject(self, field: &str) -> String {
        match self {
            Self::English => format!("kilna sent no {field} for the file."),
            Self::Russian => format!("kilna не передала {field} файла."),
        }
    }

    pub fn sending(self) -> &'static str {
        match self {
            Self::English => "Sending to MEGA",
            Self::Russian => "Отправка в MEGA",
        }
    }

    pub fn finishing(self) -> &'static str {
        match self {
            Self::English => "Waiting for MEGA to finish",
            Self::Russian => "MEGA заканчивает приём",
        }
    }

    pub fn fetching(self) -> &'static str {
        match self {
            Self::English => "Bringing back from MEGA",
            Self::Russian => "Возвращение из MEGA",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_in_russian_is_answered_in_russian_and_any_other_in_english() {
        assert_eq!(Words::of(Some("ru")), Words::Russian);
        assert_eq!(Words::of(Some("es")), Words::English);
        assert_eq!(Words::of(None), Words::English);
    }
}
