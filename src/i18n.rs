use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InterfaceLanguage {
    #[default]
    En,
    Es,
    Fr,
    De,
    Pt,
    Ja,
}

impl InterfaceLanguage {
    pub const ALL: [Self; 6] = [Self::En, Self::Es, Self::Fr, Self::De, Self::Pt, Self::Ja];

    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Es => "es",
            Self::Fr => "fr",
            Self::De => "de",
            Self::Pt => "pt",
            Self::Ja => "ja",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Es => "Español",
            Self::Fr => "Français",
            Self::De => "Deutsch",
            Self::Pt => "Português",
            Self::Ja => "日本語",
        }
    }

    pub fn from_code(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "es" | "spa" => Self::Es,
            "fr" | "fra" | "fre" => Self::Fr,
            "de" | "deu" | "ger" => Self::De,
            "pt" | "por" => Self::Pt,
            "ja" | "jpn" => Self::Ja,
            _ => Self::En,
        }
    }

    fn index(self) -> u8 {
        match self {
            Self::En => 0,
            Self::Es => 1,
            Self::Fr => 2,
            Self::De => 3,
            Self::Pt => 4,
            Self::Ja => 5,
        }
    }

    fn from_index(idx: u8) -> Self {
        match idx {
            1 => Self::Es,
            2 => Self::Fr,
            3 => Self::De,
            4 => Self::Pt,
            5 => Self::Ja,
            _ => Self::En,
        }
    }
}

static ACTIVE_LANG: AtomicU8 = AtomicU8::new(0);

pub fn set_active_language(lang: InterfaceLanguage) {
    ACTIVE_LANG.store(lang.index(), Ordering::Relaxed);
}

pub fn active_language() -> InterfaceLanguage {
    InterfaceLanguage::from_index(ACTIVE_LANG.load(Ordering::Relaxed))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKey {
    NavBoard,
    NavDiscover,
    NavLibrary,
    NavCalendar,
    NavAddons,
    NavDownloads,
    NavSettings,
    NavSearch,
    NavGoBack,
    NavFullscreenEnter,
    NavFullscreenExit,
    SettingsAccount,
    SettingsInterface,
    SettingsPlayer,
    SettingsDevice,
    SettingsStreaming,
    SettingsManageProfiles,
    SettingsShortcuts,
    SettingsHelp,
    SettingsLanguageAndDisplay,
    SettingsInterfaceLanguage,
    SettingsInterfaceLanguageSubtitle,
    SettingsTheme,
    SettingsThemeSubtitle,
    SettingsUiScale,
    DownloadsAll,
    DownloadsInProgress,
    DownloadsCompleted,
    DownloadsSearchPlaceholder,
    DownloadsAddLocal,
    DownloadsOpenLibrary,
    DetailsLike,
    DetailsLove,
    DetailsEpisodeNotifications,
    PlayerPip,
    PlayerDownloadVideo,
    PlayerDownloadSubtitles,
    AuthLogIn,
    AuthSignUp,
    AuthContinueGuest,
}

pub fn tr(key: TextKey) -> &'static str {
    tr_for(active_language(), key)
}

pub fn tr_for(lang: InterfaceLanguage, key: TextKey) -> &'static str {
    match (lang, key) {
        (InterfaceLanguage::En, TextKey::NavBoard) => "Board",
        (InterfaceLanguage::Es, TextKey::NavBoard) => "Inicio",
        (InterfaceLanguage::Fr, TextKey::NavBoard) => "Accueil",
        (InterfaceLanguage::De, TextKey::NavBoard) => "Start",
        (InterfaceLanguage::Pt, TextKey::NavBoard) => "Início",
        (InterfaceLanguage::Ja, TextKey::NavBoard) => "ホーム",

        (InterfaceLanguage::En, TextKey::NavDiscover) => "Discover",
        (InterfaceLanguage::Es, TextKey::NavDiscover) => "Explorar",
        (InterfaceLanguage::Fr, TextKey::NavDiscover) => "Découvrir",
        (InterfaceLanguage::De, TextKey::NavDiscover) => "Entdecken",
        (InterfaceLanguage::Pt, TextKey::NavDiscover) => "Descobrir",
        (InterfaceLanguage::Ja, TextKey::NavDiscover) => "見つける",

        (InterfaceLanguage::En, TextKey::NavLibrary) => "Library",
        (InterfaceLanguage::Es, TextKey::NavLibrary) => "Biblioteca",
        (InterfaceLanguage::Fr, TextKey::NavLibrary) => "Bibliothèque",
        (InterfaceLanguage::De, TextKey::NavLibrary) => "Bibliothek",
        (InterfaceLanguage::Pt, TextKey::NavLibrary) => "Biblioteca",
        (InterfaceLanguage::Ja, TextKey::NavLibrary) => "ライブラリ",

        (InterfaceLanguage::En, TextKey::NavCalendar) => "Calendar",
        (InterfaceLanguage::Es, TextKey::NavCalendar) => "Calendario",
        (InterfaceLanguage::Fr, TextKey::NavCalendar) => "Calendrier",
        (InterfaceLanguage::De, TextKey::NavCalendar) => "Kalender",
        (InterfaceLanguage::Pt, TextKey::NavCalendar) => "Calendário",
        (InterfaceLanguage::Ja, TextKey::NavCalendar) => "カレンダー",

        (InterfaceLanguage::En, TextKey::NavAddons) => "Add-ons",
        (InterfaceLanguage::Es, TextKey::NavAddons) => "Complementos",
        (InterfaceLanguage::Fr, TextKey::NavAddons) => "Extensions",
        (InterfaceLanguage::De, TextKey::NavAddons) => "Add-ons",
        (InterfaceLanguage::Pt, TextKey::NavAddons) => "Add-ons",
        (InterfaceLanguage::Ja, TextKey::NavAddons) => "アドオン",

        (InterfaceLanguage::En, TextKey::NavDownloads) => "Downloads",
        (InterfaceLanguage::Es, TextKey::NavDownloads) => "Descargas",
        (InterfaceLanguage::Fr, TextKey::NavDownloads) => "Téléchargements",
        (InterfaceLanguage::De, TextKey::NavDownloads) => "Downloads",
        (InterfaceLanguage::Pt, TextKey::NavDownloads) => "Downloads",
        (InterfaceLanguage::Ja, TextKey::NavDownloads) => "ダウンロード",

        (InterfaceLanguage::En, TextKey::NavSettings) => "Settings",
        (InterfaceLanguage::Es, TextKey::NavSettings) => "Ajustes",
        (InterfaceLanguage::Fr, TextKey::NavSettings) => "Paramètres",
        (InterfaceLanguage::De, TextKey::NavSettings) => "Einstellungen",
        (InterfaceLanguage::Pt, TextKey::NavSettings) => "Configurações",
        (InterfaceLanguage::Ja, TextKey::NavSettings) => "設定",

        (InterfaceLanguage::En, TextKey::NavSearch) => "Search",
        (InterfaceLanguage::Es, TextKey::NavSearch) => "Buscar",
        (InterfaceLanguage::Fr, TextKey::NavSearch) => "Rechercher",
        (InterfaceLanguage::De, TextKey::NavSearch) => "Suchen",
        (InterfaceLanguage::Pt, TextKey::NavSearch) => "Buscar",
        (InterfaceLanguage::Ja, TextKey::NavSearch) => "検索",

        (InterfaceLanguage::En, TextKey::NavGoBack) => "Go Back",
        (InterfaceLanguage::Es, TextKey::NavGoBack) => "Volver",
        (InterfaceLanguage::Fr, TextKey::NavGoBack) => "Retour",
        (InterfaceLanguage::De, TextKey::NavGoBack) => "Zurück",
        (InterfaceLanguage::Pt, TextKey::NavGoBack) => "Voltar",
        (InterfaceLanguage::Ja, TextKey::NavGoBack) => "戻る",

        (InterfaceLanguage::En, TextKey::NavFullscreenEnter) => "Enter Fullscreen",
        (InterfaceLanguage::Es, TextKey::NavFullscreenEnter) => "Pantalla completa",
        (InterfaceLanguage::Fr, TextKey::NavFullscreenEnter) => "Plein écran",
        (InterfaceLanguage::De, TextKey::NavFullscreenEnter) => "Vollbild",
        (InterfaceLanguage::Pt, TextKey::NavFullscreenEnter) => "Tela cheia",
        (InterfaceLanguage::Ja, TextKey::NavFullscreenEnter) => "全画面表示",

        (InterfaceLanguage::En, TextKey::NavFullscreenExit) => "Exit Fullscreen",
        (InterfaceLanguage::Es, TextKey::NavFullscreenExit) => "Salir de pantalla completa",
        (InterfaceLanguage::Fr, TextKey::NavFullscreenExit) => "Quitter le plein écran",
        (InterfaceLanguage::De, TextKey::NavFullscreenExit) => "Vollbild beenden",
        (InterfaceLanguage::Pt, TextKey::NavFullscreenExit) => "Sair da tela cheia",
        (InterfaceLanguage::Ja, TextKey::NavFullscreenExit) => "全画面を終了",

        (InterfaceLanguage::En, TextKey::SettingsAccount) => "Account",
        (InterfaceLanguage::Es, TextKey::SettingsAccount) => "Cuenta",
        (InterfaceLanguage::Fr, TextKey::SettingsAccount) => "Compte",
        (InterfaceLanguage::De, TextKey::SettingsAccount) => "Konto",
        (InterfaceLanguage::Pt, TextKey::SettingsAccount) => "Conta",
        (InterfaceLanguage::Ja, TextKey::SettingsAccount) => "アカウント",

        (InterfaceLanguage::En, TextKey::SettingsInterface) => "Interface",
        (InterfaceLanguage::Es, TextKey::SettingsInterface) => "Interfaz",
        (InterfaceLanguage::Fr, TextKey::SettingsInterface) => "Interface",
        (InterfaceLanguage::De, TextKey::SettingsInterface) => "Oberfläche",
        (InterfaceLanguage::Pt, TextKey::SettingsInterface) => "Interface",
        (InterfaceLanguage::Ja, TextKey::SettingsInterface) => "インターフェース",

        (InterfaceLanguage::En, TextKey::SettingsPlayer) => "Player",
        (InterfaceLanguage::Es, TextKey::SettingsPlayer) => "Reproductor",
        (InterfaceLanguage::Fr, TextKey::SettingsPlayer) => "Lecteur",
        (InterfaceLanguage::De, TextKey::SettingsPlayer) => "Player",
        (InterfaceLanguage::Pt, TextKey::SettingsPlayer) => "Reprodutor",
        (InterfaceLanguage::Ja, TextKey::SettingsPlayer) => "プレーヤー",

        (InterfaceLanguage::En, TextKey::SettingsDevice) => "Playback & App",
        (InterfaceLanguage::Es, TextKey::SettingsDevice) => "Reproducción y app",
        (InterfaceLanguage::Fr, TextKey::SettingsDevice) => "Lecture et app",
        (InterfaceLanguage::De, TextKey::SettingsDevice) => "Wiedergabe & App",
        (InterfaceLanguage::Pt, TextKey::SettingsDevice) => "Reprodução e app",
        (InterfaceLanguage::Ja, TextKey::SettingsDevice) => "再生とアプリ",

        (InterfaceLanguage::En, TextKey::SettingsStreaming) => "Streaming",
        (InterfaceLanguage::Es, TextKey::SettingsStreaming) => "Transmisión",
        (InterfaceLanguage::Fr, TextKey::SettingsStreaming) => "Streaming",
        (InterfaceLanguage::De, TextKey::SettingsStreaming) => "Streaming",
        (InterfaceLanguage::Pt, TextKey::SettingsStreaming) => "Streaming",
        (InterfaceLanguage::Ja, TextKey::SettingsStreaming) => "ストリーミング",

        (InterfaceLanguage::En, TextKey::SettingsManageProfiles) => "Manage Profiles",
        (InterfaceLanguage::Es, TextKey::SettingsManageProfiles) => "Gestionar perfiles",
        (InterfaceLanguage::Fr, TextKey::SettingsManageProfiles) => "Gérer les profils",
        (InterfaceLanguage::De, TextKey::SettingsManageProfiles) => "Profile verwalten",
        (InterfaceLanguage::Pt, TextKey::SettingsManageProfiles) => "Gerenciar perfis",
        (InterfaceLanguage::Ja, TextKey::SettingsManageProfiles) => "プロフィール管理",

        (InterfaceLanguage::En, TextKey::SettingsShortcuts) => "Shortcuts",
        (InterfaceLanguage::Es, TextKey::SettingsShortcuts) => "Atajos",
        (InterfaceLanguage::Fr, TextKey::SettingsShortcuts) => "Raccourcis",
        (InterfaceLanguage::De, TextKey::SettingsShortcuts) => "Tastenkürzel",
        (InterfaceLanguage::Pt, TextKey::SettingsShortcuts) => "Atalhos",
        (InterfaceLanguage::Ja, TextKey::SettingsShortcuts) => "ショートカット",

        (InterfaceLanguage::En, TextKey::SettingsHelp) => "Help & About",
        (InterfaceLanguage::Es, TextKey::SettingsHelp) => "Ayuda y acerca de",
        (InterfaceLanguage::Fr, TextKey::SettingsHelp) => "Aide et à propos",
        (InterfaceLanguage::De, TextKey::SettingsHelp) => "Hilfe & Info",
        (InterfaceLanguage::Pt, TextKey::SettingsHelp) => "Ajuda e sobre",
        (InterfaceLanguage::Ja, TextKey::SettingsHelp) => "ヘルプと情報",

        (InterfaceLanguage::En, TextKey::SettingsLanguageAndDisplay) => "Language & Display",
        (InterfaceLanguage::Es, TextKey::SettingsLanguageAndDisplay) => "Idioma y pantalla",
        (InterfaceLanguage::Fr, TextKey::SettingsLanguageAndDisplay) => "Langue et affichage",
        (InterfaceLanguage::De, TextKey::SettingsLanguageAndDisplay) => "Sprache & Anzeige",
        (InterfaceLanguage::Pt, TextKey::SettingsLanguageAndDisplay) => "Idioma e exibição",
        (InterfaceLanguage::Ja, TextKey::SettingsLanguageAndDisplay) => "言語と表示",

        (InterfaceLanguage::En, TextKey::SettingsInterfaceLanguage) => "Interface Language",
        (InterfaceLanguage::Es, TextKey::SettingsInterfaceLanguage) => "Idioma de la interfaz",
        (InterfaceLanguage::Fr, TextKey::SettingsInterfaceLanguage) => "Langue de l'interface",
        (InterfaceLanguage::De, TextKey::SettingsInterfaceLanguage) => "Sprache der Oberfläche",
        (InterfaceLanguage::Pt, TextKey::SettingsInterfaceLanguage) => "Idioma da interface",
        (InterfaceLanguage::Ja, TextKey::SettingsInterfaceLanguage) => "表示言語",

        (InterfaceLanguage::En, TextKey::SettingsInterfaceLanguageSubtitle) => {
            "Display language for menus, navigation, and labels"
        }
        (InterfaceLanguage::Es, TextKey::SettingsInterfaceLanguageSubtitle) => {
            "Idioma para menús, navegación y etiquetas"
        }
        (InterfaceLanguage::Fr, TextKey::SettingsInterfaceLanguageSubtitle) => {
            "Langue d'affichage pour les menus et la navigation"
        }
        (InterfaceLanguage::De, TextKey::SettingsInterfaceLanguageSubtitle) => {
            "Anzeigesprache für Menüs, Navigation und Beschriftungen"
        }
        (InterfaceLanguage::Pt, TextKey::SettingsInterfaceLanguageSubtitle) => {
            "Idioma de exibição para menus, navegação e rótulos"
        }
        (InterfaceLanguage::Ja, TextKey::SettingsInterfaceLanguageSubtitle) => {
            "メニューやナビゲーションの表示言語"
        }

        (InterfaceLanguage::En, TextKey::SettingsTheme) => "Theme",
        (InterfaceLanguage::Es, TextKey::SettingsTheme) => "Tema",
        (InterfaceLanguage::Fr, TextKey::SettingsTheme) => "Thème",
        (InterfaceLanguage::De, TextKey::SettingsTheme) => "Design",
        (InterfaceLanguage::Pt, TextKey::SettingsTheme) => "Tema",
        (InterfaceLanguage::Ja, TextKey::SettingsTheme) => "テーマ",

        (InterfaceLanguage::En, TextKey::SettingsThemeSubtitle) => {
            "Choose a color palette for surfaces, accents, and glass panels"
        }
        (InterfaceLanguage::Es, TextKey::SettingsThemeSubtitle) => {
            "Elige una paleta de colores para superficies, acentos y paneles"
        }
        (InterfaceLanguage::Fr, TextKey::SettingsThemeSubtitle) => {
            "Choisissez une palette de couleurs pour l'interface"
        }
        (InterfaceLanguage::De, TextKey::SettingsThemeSubtitle) => {
            "Wähle eine Farbpalette für Flächen, Akzente und Fenster"
        }
        (InterfaceLanguage::Pt, TextKey::SettingsThemeSubtitle) => {
            "Escolha uma paleta de cores para superfícies e destaques"
        }
        (InterfaceLanguage::Ja, TextKey::SettingsThemeSubtitle) => {
            "サーフェスやアクセントのカラーパレットを選択"
        }

        (InterfaceLanguage::En, TextKey::SettingsUiScale) => "UI Scale",
        (InterfaceLanguage::Es, TextKey::SettingsUiScale) => "Escala de interfaz",
        (InterfaceLanguage::Fr, TextKey::SettingsUiScale) => "Échelle de l'interface",
        (InterfaceLanguage::De, TextKey::SettingsUiScale) => "UI-Skalierung",
        (InterfaceLanguage::Pt, TextKey::SettingsUiScale) => "Escala da interface",
        (InterfaceLanguage::Ja, TextKey::SettingsUiScale) => "UIスケール",

        (InterfaceLanguage::En, TextKey::DownloadsAll) => "All",
        (InterfaceLanguage::Es, TextKey::DownloadsAll) => "Todos",
        (InterfaceLanguage::Fr, TextKey::DownloadsAll) => "Tous",
        (InterfaceLanguage::De, TextKey::DownloadsAll) => "Alle",
        (InterfaceLanguage::Pt, TextKey::DownloadsAll) => "Todos",
        (InterfaceLanguage::Ja, TextKey::DownloadsAll) => "すべて",

        (InterfaceLanguage::En, TextKey::DownloadsInProgress) => "In Progress",
        (InterfaceLanguage::Es, TextKey::DownloadsInProgress) => "En curso",
        (InterfaceLanguage::Fr, TextKey::DownloadsInProgress) => "En cours",
        (InterfaceLanguage::De, TextKey::DownloadsInProgress) => "Aktiv",
        (InterfaceLanguage::Pt, TextKey::DownloadsInProgress) => "Em andamento",
        (InterfaceLanguage::Ja, TextKey::DownloadsInProgress) => "進行中",

        (InterfaceLanguage::En, TextKey::DownloadsCompleted) => "Downloaded",
        (InterfaceLanguage::Es, TextKey::DownloadsCompleted) => "Descargados",
        (InterfaceLanguage::Fr, TextKey::DownloadsCompleted) => "Téléchargés",
        (InterfaceLanguage::De, TextKey::DownloadsCompleted) => "Heruntergeladen",
        (InterfaceLanguage::Pt, TextKey::DownloadsCompleted) => "Baixados",
        (InterfaceLanguage::Ja, TextKey::DownloadsCompleted) => "完了済み",

        (InterfaceLanguage::En, TextKey::DownloadsSearchPlaceholder) => "Search downloads",
        (InterfaceLanguage::Es, TextKey::DownloadsSearchPlaceholder) => "Buscar descargas",
        (InterfaceLanguage::Fr, TextKey::DownloadsSearchPlaceholder) => {
            "Rechercher téléchargements"
        }
        (InterfaceLanguage::De, TextKey::DownloadsSearchPlaceholder) => "Downloads durchsuchen",
        (InterfaceLanguage::Pt, TextKey::DownloadsSearchPlaceholder) => "Buscar downloads",
        (InterfaceLanguage::Ja, TextKey::DownloadsSearchPlaceholder) => "ダウンロードを検索",

        (InterfaceLanguage::En, TextKey::DownloadsAddLocal) => "Add local files",
        (InterfaceLanguage::Es, TextKey::DownloadsAddLocal) => "Añadir archivos locales",
        (InterfaceLanguage::Fr, TextKey::DownloadsAddLocal) => "Ajouter des fichiers locaux",
        (InterfaceLanguage::De, TextKey::DownloadsAddLocal) => "Lokale Dateien hinzufügen",
        (InterfaceLanguage::Pt, TextKey::DownloadsAddLocal) => "Adicionar arquivos locais",
        (InterfaceLanguage::Ja, TextKey::DownloadsAddLocal) => "ローカルファイルを追加",

        (InterfaceLanguage::En, TextKey::DownloadsOpenLibrary) => "Open Library",
        (InterfaceLanguage::Es, TextKey::DownloadsOpenLibrary) => "Abrir biblioteca",
        (InterfaceLanguage::Fr, TextKey::DownloadsOpenLibrary) => "Ouvrir la bibliothèque",
        (InterfaceLanguage::De, TextKey::DownloadsOpenLibrary) => "Bibliothek öffnen",
        (InterfaceLanguage::Pt, TextKey::DownloadsOpenLibrary) => "Abrir biblioteca",
        (InterfaceLanguage::Ja, TextKey::DownloadsOpenLibrary) => "ライブラリを開く",

        (InterfaceLanguage::En, TextKey::DetailsLike) => "Like this title",
        (InterfaceLanguage::Es, TextKey::DetailsLike) => "Me gusta este título",
        (InterfaceLanguage::Fr, TextKey::DetailsLike) => "J'aime ce titre",
        (InterfaceLanguage::De, TextKey::DetailsLike) => "Gefällt mir",
        (InterfaceLanguage::Pt, TextKey::DetailsLike) => "Curtir este título",
        (InterfaceLanguage::Ja, TextKey::DetailsLike) => "いいね",

        (InterfaceLanguage::En, TextKey::DetailsLove) => "Love this title",
        (InterfaceLanguage::Es, TextKey::DetailsLove) => "Me encanta este título",
        (InterfaceLanguage::Fr, TextKey::DetailsLove) => "J'adore ce titre",
        (InterfaceLanguage::De, TextKey::DetailsLove) => "Favorit",
        (InterfaceLanguage::Pt, TextKey::DetailsLove) => "Amei este título",
        (InterfaceLanguage::Ja, TextKey::DetailsLove) => "お気に入り",

        (InterfaceLanguage::En, TextKey::DetailsEpisodeNotifications) => "Episode Notifications",
        (InterfaceLanguage::Es, TextKey::DetailsEpisodeNotifications) => "Avisos de episodios",
        (InterfaceLanguage::Fr, TextKey::DetailsEpisodeNotifications) => "Notifications d'épisodes",
        (InterfaceLanguage::De, TextKey::DetailsEpisodeNotifications) => {
            "Episoden-Benachrichtigungen"
        }
        (InterfaceLanguage::Pt, TextKey::DetailsEpisodeNotifications) => {
            "Notificações de episódios"
        }
        (InterfaceLanguage::Ja, TextKey::DetailsEpisodeNotifications) => "エピソード通知",

        (InterfaceLanguage::En, TextKey::PlayerPip) => "Picture-in-Picture",
        (InterfaceLanguage::Es, TextKey::PlayerPip) => "Imagen en imagen",
        (InterfaceLanguage::Fr, TextKey::PlayerPip) => "Image dans l'image",
        (InterfaceLanguage::De, TextKey::PlayerPip) => "Bild-in-Bild",
        (InterfaceLanguage::Pt, TextKey::PlayerPip) => "Picture-in-Picture",
        (InterfaceLanguage::Ja, TextKey::PlayerPip) => "ピクチャ・イン・ピクチャ",

        (InterfaceLanguage::En, TextKey::PlayerDownloadVideo) => "Download Video",
        (InterfaceLanguage::Es, TextKey::PlayerDownloadVideo) => "Descargar vídeo",
        (InterfaceLanguage::Fr, TextKey::PlayerDownloadVideo) => "Télécharger la vidéo",
        (InterfaceLanguage::De, TextKey::PlayerDownloadVideo) => "Video herunterladen",
        (InterfaceLanguage::Pt, TextKey::PlayerDownloadVideo) => "Baixar vídeo",
        (InterfaceLanguage::Ja, TextKey::PlayerDownloadVideo) => "動画をダウンロード",

        (InterfaceLanguage::En, TextKey::PlayerDownloadSubtitles) => "Download Subtitles",
        (InterfaceLanguage::Es, TextKey::PlayerDownloadSubtitles) => "Descargar subtítulos",
        (InterfaceLanguage::Fr, TextKey::PlayerDownloadSubtitles) => "Télécharger les sous-titres",
        (InterfaceLanguage::De, TextKey::PlayerDownloadSubtitles) => "Untertitel herunterladen",
        (InterfaceLanguage::Pt, TextKey::PlayerDownloadSubtitles) => "Baixar legendas",
        (InterfaceLanguage::Ja, TextKey::PlayerDownloadSubtitles) => "字幕をダウンロード",

        (InterfaceLanguage::En, TextKey::AuthLogIn) => "Log in",
        (InterfaceLanguage::Es, TextKey::AuthLogIn) => "Iniciar sesión",
        (InterfaceLanguage::Fr, TextKey::AuthLogIn) => "Se connecter",
        (InterfaceLanguage::De, TextKey::AuthLogIn) => "Anmelden",
        (InterfaceLanguage::Pt, TextKey::AuthLogIn) => "Entrar",
        (InterfaceLanguage::Ja, TextKey::AuthLogIn) => "ログイン",

        (InterfaceLanguage::En, TextKey::AuthSignUp) => "Sign up",
        (InterfaceLanguage::Es, TextKey::AuthSignUp) => "Registrarse",
        (InterfaceLanguage::Fr, TextKey::AuthSignUp) => "Créer un compte",
        (InterfaceLanguage::De, TextKey::AuthSignUp) => "Registrieren",
        (InterfaceLanguage::Pt, TextKey::AuthSignUp) => "Criar conta",
        (InterfaceLanguage::Ja, TextKey::AuthSignUp) => "新規登録",

        (InterfaceLanguage::En, TextKey::AuthContinueGuest) => "Continue as Guest",
        (InterfaceLanguage::Es, TextKey::AuthContinueGuest) => "Continuar como invitado",
        (InterfaceLanguage::Fr, TextKey::AuthContinueGuest) => "Continuer en invité",
        (InterfaceLanguage::De, TextKey::AuthContinueGuest) => "Als Gast fortfahren",
        (InterfaceLanguage::Pt, TextKey::AuthContinueGuest) => "Continuar como visitante",
        (InterfaceLanguage::Ja, TextKey::AuthContinueGuest) => "ゲストとして続行",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_round_trips_and_translates_keys() {
        for lang in InterfaceLanguage::ALL {
            assert_eq!(InterfaceLanguage::from_code(lang.code()), lang);
            assert!(!lang.label().is_empty());
            assert!(!tr_for(lang, TextKey::NavBoard).is_empty());
            assert!(!tr_for(lang, TextKey::SettingsTheme).is_empty());
            assert!(!tr_for(lang, TextKey::PlayerDownloadVideo).is_empty());
        }
        assert_eq!(
            tr_for(InterfaceLanguage::Es, TextKey::NavLibrary),
            "Biblioteca"
        );
        assert_eq!(tr_for(InterfaceLanguage::Ja, TextKey::NavSettings), "設定");
        assert_eq!(
            InterfaceLanguage::from_code("unknown"),
            InterfaceLanguage::En
        );
    }
}
