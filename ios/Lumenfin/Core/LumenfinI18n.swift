import Foundation
import Observation

public enum InterfaceLanguage: String, CaseIterable, Codable, Hashable, Identifiable, Sendable {
    case en
    case es
    case fr
    case de
    case pt
    case ja

    public var id: String {
        rawValue
    }

    public var code: String {
        rawValue
    }

    public var label: String {
        switch self {
        case .en: return "English"
        case .es: return "Español"
        case .fr: return "Français"
        case .de: return "Deutsch"
        case .pt: return "Português"
        case .ja: return "日本語"
        }
    }

    public static func fromCode(_ raw: String) -> InterfaceLanguage {
        switch raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "es", "spa": return .es
        case "fr", "fra", "fre": return .fr
        case "de", "deu", "ger": return .de
        case "pt", "por": return .pt
        case "ja", "jpn": return .ja
        default: return .en
        }
    }
}

public enum L10nKey: CaseIterable, Hashable, Sendable {
    case navHome
    case navBoard
    case navDiscover
    case navLibrary
    case navCalendar
    case navAddons
    case navDownloads
    case navSettings
    case navSearch
    case navGoBack
    case navFullscreenEnter
    case navFullscreenExit
    case settingsAccount
    case settingsInterface
    case settingsPlayer
    case settingsSubtitles
    case settingsAddons
    case settingsProfiles
    case settingsDevice
    case settingsStreaming
    case settingsManageProfiles
    case settingsShortcuts
    case settingsHelp
    case settingsLanguageAndDisplay
    case settingsInterfaceLanguage
    case settingsInterfaceLanguageSubtitle
    case settingsTheme
    case settingsThemeSubtitle
    case settingsUiScale
    case settingsWatchHistory
    case downloadsAll
    case downloadsInProgress
    case downloadsCompleted
    case downloadsSearchPlaceholder
    case downloadsAddLocal
    case downloadsOpenLibrary
    case downloadsEmpty
    case downloadsPlayOffline
    case downloadsRetry
    case downloadsCancel
    case downloadsDelete
    case detailsLike
    case detailsLove
    case detailsEpisodeNotifications
    case detailsEpisodeNotificationsOn
    case detailsEpisodeNotificationsOff
    case detailsDigitalReleaseNotifications
    case detailsDigitalReleaseNotificationsOn
    case detailsDigitalReleaseNotificationsOff
    case detailsDigitalReleaseAvailable
    case detailsCast
    case detailsTrailers
    case detailsEpisodes
    case detailsSeasons
    case detailsMovieDetails
    case detailsSeriesDetails
    case playerPip
    case playerDownloadVideo
    case playerDownloadSubtitles
    case calendarToday
    case calendarRefresh
    case calendarUpcoming
    case calendarRecentlyAired
    case calendarWatched
    case calendarUnwatched
    case librarySaved
    case libraryContinueWatching
    case libraryDownloads
    case authLogIn
    case authSignUp
    case authContinueGuest
}

@MainActor
@Observable
public final class AppLanguageState {
    public static let shared = AppLanguageState()

    public var activeLanguage: InterfaceLanguage = .en

    public init(activeLanguage: InterfaceLanguage = .en) {
        self.activeLanguage = activeLanguage
    }

    public func apply(languageCode: String) {
        activeLanguage = InterfaceLanguage.fromCode(languageCode)
    }
}

public enum L10n {
    @MainActor
    public static func tr(_ key: L10nKey) -> String {
        tr(key, language: AppLanguageState.shared.activeLanguage)
    }

    public static func tr(_ key: L10nKey, language: InterfaceLanguage) -> String {
        switch (language, key) {
        case (.en, .navHome): return "Home"
        case (.es, .navHome): return "Inicio"
        case (.fr, .navHome): return "Accueil"
        case (.de, .navHome): return "Start"
        case (.pt, .navHome): return "Início"
        case (.ja, .navHome): return "ホーム"

        case (.en, .navBoard): return "Board"
        case (.es, .navBoard): return "Inicio"
        case (.fr, .navBoard): return "Accueil"
        case (.de, .navBoard): return "Start"
        case (.pt, .navBoard): return "Início"
        case (.ja, .navBoard): return "ホーム"

        case (.en, .navDiscover): return "Discover"
        case (.es, .navDiscover): return "Explorar"
        case (.fr, .navDiscover): return "Découvrir"
        case (.de, .navDiscover): return "Entdecken"
        case (.pt, .navDiscover): return "Descobrir"
        case (.ja, .navDiscover): return "見つける"

        case (.en, .navLibrary): return "Library"
        case (.es, .navLibrary): return "Biblioteca"
        case (.fr, .navLibrary): return "Bibliothèque"
        case (.de, .navLibrary): return "Bibliothek"
        case (.pt, .navLibrary): return "Biblioteca"
        case (.ja, .navLibrary): return "ライブラリ"

        case (.en, .navCalendar): return "Calendar"
        case (.es, .navCalendar): return "Calendario"
        case (.fr, .navCalendar): return "Calendrier"
        case (.de, .navCalendar): return "Kalender"
        case (.pt, .navCalendar): return "Calendário"
        case (.ja, .navCalendar): return "カレンダー"

        case (.en, .navAddons): return "Add-ons"
        case (.es, .navAddons): return "Complementos"
        case (.fr, .navAddons): return "Extensions"
        case (.de, .navAddons): return "Add-ons"
        case (.pt, .navAddons): return "Add-ons"
        case (.ja, .navAddons): return "アドオン"

        case (.en, .navDownloads): return "Downloads"
        case (.es, .navDownloads): return "Descargas"
        case (.fr, .navDownloads): return "Téléchargements"
        case (.de, .navDownloads): return "Downloads"
        case (.pt, .navDownloads): return "Downloads"
        case (.ja, .navDownloads): return "ダウンロード"

        case (.en, .navSettings): return "Settings"
        case (.es, .navSettings): return "Ajustes"
        case (.fr, .navSettings): return "Paramètres"
        case (.de, .navSettings): return "Einstellungen"
        case (.pt, .navSettings): return "Configurações"
        case (.ja, .navSettings): return "設定"

        case (.en, .navSearch): return "Search"
        case (.es, .navSearch): return "Buscar"
        case (.fr, .navSearch): return "Rechercher"
        case (.de, .navSearch): return "Suchen"
        case (.pt, .navSearch): return "Buscar"
        case (.ja, .navSearch): return "検索"

        case (.en, .navGoBack): return "Go Back"
        case (.es, .navGoBack): return "Volver"
        case (.fr, .navGoBack): return "Retour"
        case (.de, .navGoBack): return "Zurück"
        case (.pt, .navGoBack): return "Voltar"
        case (.ja, .navGoBack): return "戻る"

        case (.en, .navFullscreenEnter): return "Enter Fullscreen"
        case (.es, .navFullscreenEnter): return "Pantalla completa"
        case (.fr, .navFullscreenEnter): return "Plein écran"
        case (.de, .navFullscreenEnter): return "Vollbild"
        case (.pt, .navFullscreenEnter): return "Tela cheia"
        case (.ja, .navFullscreenEnter): return "全画面表示"

        case (.en, .navFullscreenExit): return "Exit Fullscreen"
        case (.es, .navFullscreenExit): return "Salir de pantalla completa"
        case (.fr, .navFullscreenExit): return "Quitter le plein écran"
        case (.de, .navFullscreenExit): return "Vollbild beenden"
        case (.pt, .navFullscreenExit): return "Sair da tela cheia"
        case (.ja, .navFullscreenExit): return "全画面を終了"

        case (.en, .settingsAccount): return "Account"
        case (.es, .settingsAccount): return "Cuenta"
        case (.fr, .settingsAccount): return "Compte"
        case (.de, .settingsAccount): return "Konto"
        case (.pt, .settingsAccount): return "Conta"
        case (.ja, .settingsAccount): return "アカウント"

        case (.en, .settingsInterface): return "Interface"
        case (.es, .settingsInterface): return "Interfaz"
        case (.fr, .settingsInterface): return "Interface"
        case (.de, .settingsInterface): return "Oberfläche"
        case (.pt, .settingsInterface): return "Interface"
        case (.ja, .settingsInterface): return "インターフェース"

        case (.en, .settingsPlayer): return "Player"
        case (.es, .settingsPlayer): return "Reproductor"
        case (.fr, .settingsPlayer): return "Lecteur"
        case (.de, .settingsPlayer): return "Player"
        case (.pt, .settingsPlayer): return "Reprodutor"
        case (.ja, .settingsPlayer): return "プレーヤー"

        case (.en, .settingsSubtitles): return "Subtitles"
        case (.es, .settingsSubtitles): return "Subtítulos"
        case (.fr, .settingsSubtitles): return "Sous-titres"
        case (.de, .settingsSubtitles): return "Untertitel"
        case (.pt, .settingsSubtitles): return "Legendas"
        case (.ja, .settingsSubtitles): return "字幕"

        case (.en, .settingsAddons): return "Add-ons"
        case (.es, .settingsAddons): return "Complementos"
        case (.fr, .settingsAddons): return "Extensions"
        case (.de, .settingsAddons): return "Add-ons"
        case (.pt, .settingsAddons): return "Add-ons"
        case (.ja, .settingsAddons): return "アドオン"

        case (.en, .settingsProfiles): return "Profiles"
        case (.es, .settingsProfiles): return "Perfiles"
        case (.fr, .settingsProfiles): return "Profils"
        case (.de, .settingsProfiles): return "Profile"
        case (.pt, .settingsProfiles): return "Perfis"
        case (.ja, .settingsProfiles): return "プロフィール"

        case (.en, .settingsDevice): return "Playback & App"
        case (.es, .settingsDevice): return "Reproducción y app"
        case (.fr, .settingsDevice): return "Lecture et app"
        case (.de, .settingsDevice): return "Wiedergabe & App"
        case (.pt, .settingsDevice): return "Reprodução e app"
        case (.ja, .settingsDevice): return "再生とアプリ"

        case (.en, .settingsStreaming): return "Streaming"
        case (.es, .settingsStreaming): return "Transmisión"
        case (.fr, .settingsStreaming): return "Streaming"
        case (.de, .settingsStreaming): return "Streaming"
        case (.pt, .settingsStreaming): return "Streaming"
        case (.ja, .settingsStreaming): return "ストリーミング"

        case (.en, .settingsManageProfiles): return "Manage Profiles"
        case (.es, .settingsManageProfiles): return "Gestionar perfiles"
        case (.fr, .settingsManageProfiles): return "Gérer les profils"
        case (.de, .settingsManageProfiles): return "Profile verwalten"
        case (.pt, .settingsManageProfiles): return "Gerenciar perfis"
        case (.ja, .settingsManageProfiles): return "プロフィール管理"

        case (.en, .settingsShortcuts): return "Shortcuts"
        case (.es, .settingsShortcuts): return "Atajos"
        case (.fr, .settingsShortcuts): return "Raccourcis"
        case (.de, .settingsShortcuts): return "Tastenkürzel"
        case (.pt, .settingsShortcuts): return "Atalhos"
        case (.ja, .settingsShortcuts): return "ショートカット"

        case (.en, .settingsHelp): return "Help & About"
        case (.es, .settingsHelp): return "Ayuda y acerca de"
        case (.fr, .settingsHelp): return "Aide et à propos"
        case (.de, .settingsHelp): return "Hilfe & Info"
        case (.pt, .settingsHelp): return "Ajuda e sobre"
        case (.ja, .settingsHelp): return "ヘルプと情報"

        case (.en, .settingsLanguageAndDisplay): return "Language & Display"
        case (.es, .settingsLanguageAndDisplay): return "Idioma y pantalla"
        case (.fr, .settingsLanguageAndDisplay): return "Langue et affichage"
        case (.de, .settingsLanguageAndDisplay): return "Sprache & Anzeige"
        case (.pt, .settingsLanguageAndDisplay): return "Idioma e exibição"
        case (.ja, .settingsLanguageAndDisplay): return "言語と表示"

        case (.en, .settingsInterfaceLanguage): return "Interface Language"
        case (.es, .settingsInterfaceLanguage): return "Idioma de la interfaz"
        case (.fr, .settingsInterfaceLanguage): return "Langue de l'interface"
        case (.de, .settingsInterfaceLanguage): return "Sprache der Oberfläche"
        case (.pt, .settingsInterfaceLanguage): return "Idioma da interface"
        case (.ja, .settingsInterfaceLanguage): return "表示言語"

        case (.en, .settingsInterfaceLanguageSubtitle):
            return "Display language for menus, navigation, and labels"
        case (.es, .settingsInterfaceLanguageSubtitle):
            return "Idioma para menús, navegación y etiquetas"
        case (.fr, .settingsInterfaceLanguageSubtitle):
            return "Langue d'affichage pour les menus et la navigation"
        case (.de, .settingsInterfaceLanguageSubtitle):
            return "Anzeigesprache für Menüs, Navigation und Beschriftungen"
        case (.pt, .settingsInterfaceLanguageSubtitle):
            return "Idioma de exibição para menus, navegação e rótulos"
        case (.ja, .settingsInterfaceLanguageSubtitle):
            return "メニューやナビゲーションの表示言語"

        case (.en, .settingsTheme): return "Theme"
        case (.es, .settingsTheme): return "Tema"
        case (.fr, .settingsTheme): return "Thème"
        case (.de, .settingsTheme): return "Design"
        case (.pt, .settingsTheme): return "Tema"
        case (.ja, .settingsTheme): return "テーマ"

        case (.en, .settingsThemeSubtitle):
            return "Choose a color palette for surfaces, accents, and glass panels"
        case (.es, .settingsThemeSubtitle):
            return "Elige una paleta de colores para superficies, acentos y paneles"
        case (.fr, .settingsThemeSubtitle):
            return "Choisissez une palette de couleurs pour l'interface"
        case (.de, .settingsThemeSubtitle):
            return "Wähle eine Farbpalette für Flächen, Akzente und Fenster"
        case (.pt, .settingsThemeSubtitle):
            return "Escolha uma paleta de cores para superfícies e destaques"
        case (.ja, .settingsThemeSubtitle):
            return "サーフェスやアクセントのカラーパレットを選択"

        case (.en, .settingsUiScale): return "UI Scale"
        case (.es, .settingsUiScale): return "Escala de interfaz"
        case (.fr, .settingsUiScale): return "Échelle de l'interface"
        case (.de, .settingsUiScale): return "UI-Skalierung"
        case (.pt, .settingsUiScale): return "Escala da interface"
        case (.ja, .settingsUiScale): return "UIスケール"

        case (.en, .settingsWatchHistory): return "Watch History"
        case (.es, .settingsWatchHistory): return "Historial de reproducción"
        case (.fr, .settingsWatchHistory): return "Historique de lecture"
        case (.de, .settingsWatchHistory): return "Wiedergabeverlauf"
        case (.pt, .settingsWatchHistory): return "Histórico de reprodução"
        case (.ja, .settingsWatchHistory): return "視聴履歴"

        case (.en, .downloadsAll): return "All"
        case (.es, .downloadsAll): return "Todos"
        case (.fr, .downloadsAll): return "Tous"
        case (.de, .downloadsAll): return "Alle"
        case (.pt, .downloadsAll): return "Todos"
        case (.ja, .downloadsAll): return "すべて"

        case (.en, .downloadsInProgress): return "In Progress"
        case (.es, .downloadsInProgress): return "En curso"
        case (.fr, .downloadsInProgress): return "En cours"
        case (.de, .downloadsInProgress): return "Aktiv"
        case (.pt, .downloadsInProgress): return "Em andamento"
        case (.ja, .downloadsInProgress): return "進行中"

        case (.en, .downloadsCompleted): return "Downloaded"
        case (.es, .downloadsCompleted): return "Descargados"
        case (.fr, .downloadsCompleted): return "Téléchargés"
        case (.de, .downloadsCompleted): return "Heruntergeladen"
        case (.pt, .downloadsCompleted): return "Baixados"
        case (.ja, .downloadsCompleted): return "完了済み"

        case (.en, .downloadsSearchPlaceholder): return "Search downloads"
        case (.es, .downloadsSearchPlaceholder): return "Buscar descargas"
        case (.fr, .downloadsSearchPlaceholder): return "Rechercher téléchargements"
        case (.de, .downloadsSearchPlaceholder): return "Downloads durchsuchen"
        case (.pt, .downloadsSearchPlaceholder): return "Buscar downloads"
        case (.ja, .downloadsSearchPlaceholder): return "ダウンロードを検索"

        case (.en, .downloadsAddLocal): return "Add local files"
        case (.es, .downloadsAddLocal): return "Añadir archivos locales"
        case (.fr, .downloadsAddLocal): return "Ajouter des fichiers locaux"
        case (.de, .downloadsAddLocal): return "Lokale Dateien hinzufügen"
        case (.pt, .downloadsAddLocal): return "Adicionar arquivos locais"
        case (.ja, .downloadsAddLocal): return "ローカルファイルを追加"

        case (.en, .downloadsOpenLibrary): return "Open Library"
        case (.es, .downloadsOpenLibrary): return "Abrir biblioteca"
        case (.fr, .downloadsOpenLibrary): return "Ouvrir la bibliothèque"
        case (.de, .downloadsOpenLibrary): return "Bibliothek öffnen"
        case (.pt, .downloadsOpenLibrary): return "Abrir biblioteca"
        case (.ja, .downloadsOpenLibrary): return "ライブラリを開く"

        case (.en, .downloadsEmpty): return "No Downloads"
        case (.es, .downloadsEmpty): return "Sin descargas"
        case (.fr, .downloadsEmpty): return "Aucun téléchargement"
        case (.de, .downloadsEmpty): return "Keine Downloads"
        case (.pt, .downloadsEmpty): return "Sem downloads"
        case (.ja, .downloadsEmpty): return "ダウンロードなし"

        case (.en, .downloadsPlayOffline): return "Play Offline"
        case (.es, .downloadsPlayOffline): return "Reproducir sin conexión"
        case (.fr, .downloadsPlayOffline): return "Lire hors ligne"
        case (.de, .downloadsPlayOffline): return "Offline abspielen"
        case (.pt, .downloadsPlayOffline): return "Reproduzir offline"
        case (.ja, .downloadsPlayOffline): return "オフライン再生"

        case (.en, .downloadsRetry): return "Retry"
        case (.es, .downloadsRetry): return "Reintentar"
        case (.fr, .downloadsRetry): return "Réessayer"
        case (.de, .downloadsRetry): return "Wiederholen"
        case (.pt, .downloadsRetry): return "Tentar novamente"
        case (.ja, .downloadsRetry): return "再試行"

        case (.en, .downloadsCancel): return "Cancel"
        case (.es, .downloadsCancel): return "Cancelar"
        case (.fr, .downloadsCancel): return "Annuler"
        case (.de, .downloadsCancel): return "Abbrechen"
        case (.pt, .downloadsCancel): return "Cancelar"
        case (.ja, .downloadsCancel): return "キャンセル"

        case (.en, .downloadsDelete): return "Delete"
        case (.es, .downloadsDelete): return "Eliminar"
        case (.fr, .downloadsDelete): return "Supprimer"
        case (.de, .downloadsDelete): return "Löschen"
        case (.pt, .downloadsDelete): return "Excluir"
        case (.ja, .downloadsDelete): return "削除"

        case (.en, .detailsLike): return "Like this title"
        case (.es, .detailsLike): return "Me gusta este título"
        case (.fr, .detailsLike): return "J'aime ce titre"
        case (.de, .detailsLike): return "Gefällt mir"
        case (.pt, .detailsLike): return "Curtir este título"
        case (.ja, .detailsLike): return "いいね"

        case (.en, .detailsLove): return "Love this title"
        case (.es, .detailsLove): return "Me encanta este título"
        case (.fr, .detailsLove): return "J'adore ce titre"
        case (.de, .detailsLove): return "Favorit"
        case (.pt, .detailsLove): return "Amei este título"
        case (.ja, .detailsLove): return "お気に入り"

        case (.en, .detailsEpisodeNotifications): return "Episode Notifications"
        case (.es, .detailsEpisodeNotifications): return "Avisos de episodios"
        case (.fr, .detailsEpisodeNotifications): return "Notifications d'épisodes"
        case (.de, .detailsEpisodeNotifications): return "Episoden-Benachrichtigungen"
        case (.pt, .detailsEpisodeNotifications): return "Notificações de episódios"
        case (.ja, .detailsEpisodeNotifications): return "エピソード通知"

        case (.en, .detailsEpisodeNotificationsOn): return "Episode Notifications On"
        case (.es, .detailsEpisodeNotificationsOn): return "Avisos de episodios activados"
        case (.fr, .detailsEpisodeNotificationsOn): return "Notifications d'épisodes activées"
        case (.de, .detailsEpisodeNotificationsOn): return "Episoden-Benachrichtigungen ein"
        case (.pt, .detailsEpisodeNotificationsOn): return "Notificações de episódios ativadas"
        case (.ja, .detailsEpisodeNotificationsOn): return "エピソード通知オン"

        case (.en, .detailsEpisodeNotificationsOff): return "Episode Notifications Off"
        case (.es, .detailsEpisodeNotificationsOff): return "Avisos de episodios desactivados"
        case (.fr, .detailsEpisodeNotificationsOff): return "Notifications d'épisodes désactivées"
        case (.de, .detailsEpisodeNotificationsOff): return "Episoden-Benachrichtigungen aus"
        case (.pt, .detailsEpisodeNotificationsOff): return "Notificações de episódios desativadas"
        case (.ja, .detailsEpisodeNotificationsOff): return "エピソード通知オフ"

        case (.en, .detailsDigitalReleaseNotifications): return "Digital Release Notifications"
        case (.es, .detailsDigitalReleaseNotifications): return "Avisos de estreno digital"
        case (.fr, .detailsDigitalReleaseNotifications): return "Notifications de sortie numérique"
        case (.de, .detailsDigitalReleaseNotifications): return "Digital-Release-Benachrichtigungen"
        case (.pt, .detailsDigitalReleaseNotifications): return "Notificações de lançamento digital"
        case (.ja, .detailsDigitalReleaseNotifications): return "デジタル配信通知"

        case (.en, .detailsDigitalReleaseNotificationsOn): return "Digital Release Notifications On"
        case (.es, .detailsDigitalReleaseNotificationsOn): return "Avisos de estreno digital activados"
        case (.fr, .detailsDigitalReleaseNotificationsOn): return "Notifications de sortie numérique activées"
        case (.de, .detailsDigitalReleaseNotificationsOn): return "Digital-Release-Benachrichtigungen ein"
        case (.pt, .detailsDigitalReleaseNotificationsOn): return "Notificações de lançamento digital ativadas"
        case (.ja, .detailsDigitalReleaseNotificationsOn): return "デジタル配信通知オン"

        case (.en, .detailsDigitalReleaseNotificationsOff): return "Digital Release Notifications Off"
        case (.es, .detailsDigitalReleaseNotificationsOff): return "Avisos de estreno digital desactivados"
        case (.fr, .detailsDigitalReleaseNotificationsOff): return "Notifications de sortie numérique désactivées"
        case (.de, .detailsDigitalReleaseNotificationsOff): return "Digital-Release-Benachrichtigungen aus"
        case (.pt, .detailsDigitalReleaseNotificationsOff): return "Notificações de lançamento digital desativadas"
        case (.ja, .detailsDigitalReleaseNotificationsOff): return "デジタル配信通知オフ"

        case (.en, .detailsDigitalReleaseAvailable): return "Digital Release Available"
        case (.es, .detailsDigitalReleaseAvailable): return "Estreno digital disponible"
        case (.fr, .detailsDigitalReleaseAvailable): return "Sortie numérique disponible"
        case (.de, .detailsDigitalReleaseAvailable): return "Digitaler Release verfügbar"
        case (.pt, .detailsDigitalReleaseAvailable): return "Lançamento digital disponível"
        case (.ja, .detailsDigitalReleaseAvailable): return "デジタル配信中"

        case (.en, .detailsCast): return "Cast"
        case (.es, .detailsCast): return "Reparto"
        case (.fr, .detailsCast): return "Distribution"
        case (.de, .detailsCast): return "Besetzung"
        case (.pt, .detailsCast): return "Elenco"
        case (.ja, .detailsCast): return "キャスト"

        case (.en, .detailsTrailers): return "Trailers"
        case (.es, .detailsTrailers): return "Tráileres"
        case (.fr, .detailsTrailers): return "Bandes-annonces"
        case (.de, .detailsTrailers): return "Trailer"
        case (.pt, .detailsTrailers): return "Trailers"
        case (.ja, .detailsTrailers): return "予告編"

        case (.en, .detailsEpisodes): return "Episodes"
        case (.es, .detailsEpisodes): return "Episodios"
        case (.fr, .detailsEpisodes): return "Épisodes"
        case (.de, .detailsEpisodes): return "Episoden"
        case (.pt, .detailsEpisodes): return "Episódios"
        case (.ja, .detailsEpisodes): return "エピソード"

        case (.en, .detailsSeasons): return "Seasons"
        case (.es, .detailsSeasons): return "Temporadas"
        case (.fr, .detailsSeasons): return "Saisons"
        case (.de, .detailsSeasons): return "Staffeln"
        case (.pt, .detailsSeasons): return "Temporadas"
        case (.ja, .detailsSeasons): return "シーズン"

        case (.en, .detailsMovieDetails): return "Movie Details"
        case (.es, .detailsMovieDetails): return "Detalles de la película"
        case (.fr, .detailsMovieDetails): return "Détails du film"
        case (.de, .detailsMovieDetails): return "Filmdetails"
        case (.pt, .detailsMovieDetails): return "Detalhes do filme"
        case (.ja, .detailsMovieDetails): return "映画の詳細"

        case (.en, .detailsSeriesDetails): return "Series Details"
        case (.es, .detailsSeriesDetails): return "Detalles de la serie"
        case (.fr, .detailsSeriesDetails): return "Détails de la série"
        case (.de, .detailsSeriesDetails): return "Seriendetails"
        case (.pt, .detailsSeriesDetails): return "Detalhes da série"
        case (.ja, .detailsSeriesDetails): return "シリーズの詳細"

        case (.en, .playerPip): return "Picture-in-Picture"
        case (.es, .playerPip): return "Imagen en imagen"
        case (.fr, .playerPip): return "Image dans l'image"
        case (.de, .playerPip): return "Bild-in-Bild"
        case (.pt, .playerPip): return "Picture-in-Picture"
        case (.ja, .playerPip): return "ピクチャ・イン・ピクチャ"

        case (.en, .playerDownloadVideo): return "Download Video"
        case (.es, .playerDownloadVideo): return "Descargar vídeo"
        case (.fr, .playerDownloadVideo): return "Télécharger la vidéo"
        case (.de, .playerDownloadVideo): return "Video herunterladen"
        case (.pt, .playerDownloadVideo): return "Baixar vídeo"
        case (.ja, .playerDownloadVideo): return "動画をダウンロード"

        case (.en, .playerDownloadSubtitles): return "Download Subtitles"
        case (.es, .playerDownloadSubtitles): return "Descargar subtítulos"
        case (.fr, .playerDownloadSubtitles): return "Télécharger les sous-titres"
        case (.de, .playerDownloadSubtitles): return "Untertitel herunterladen"
        case (.pt, .playerDownloadSubtitles): return "Baixar legendas"
        case (.ja, .playerDownloadSubtitles): return "字幕をダウンロード"

        case (.en, .calendarToday): return "Today"
        case (.es, .calendarToday): return "Hoy"
        case (.fr, .calendarToday): return "Aujourd'hui"
        case (.de, .calendarToday): return "Heute"
        case (.pt, .calendarToday): return "Hoje"
        case (.ja, .calendarToday): return "今日"

        case (.en, .calendarRefresh): return "Refresh"
        case (.es, .calendarRefresh): return "Actualizar"
        case (.fr, .calendarRefresh): return "Actualiser"
        case (.de, .calendarRefresh): return "Aktualisieren"
        case (.pt, .calendarRefresh): return "Atualizar"
        case (.ja, .calendarRefresh): return "更新"

        case (.en, .calendarUpcoming): return "Upcoming"
        case (.es, .calendarUpcoming): return "Próximos"
        case (.fr, .calendarUpcoming): return "À venir"
        case (.de, .calendarUpcoming): return "Demnächst"
        case (.pt, .calendarUpcoming): return "Em breve"
        case (.ja, .calendarUpcoming): return "配信予定"

        case (.en, .calendarRecentlyAired): return "Recently Aired"
        case (.es, .calendarRecentlyAired): return "Emitidos recientemente"
        case (.fr, .calendarRecentlyAired): return "Diffusés récemment"
        case (.de, .calendarRecentlyAired): return "Kürzlich ausgestrahlt"
        case (.pt, .calendarRecentlyAired): return "Exibidos recentemente"
        case (.ja, .calendarRecentlyAired): return "最近の配信"

        case (.en, .calendarWatched): return "Watched"
        case (.es, .calendarWatched): return "Vistos"
        case (.fr, .calendarWatched): return "Vus"
        case (.de, .calendarWatched): return "Gesehen"
        case (.pt, .calendarWatched): return "Assistidos"
        case (.ja, .calendarWatched): return "視聴済み"

        case (.en, .calendarUnwatched): return "Unwatched"
        case (.es, .calendarUnwatched): return "Sin ver"
        case (.fr, .calendarUnwatched): return "Non vus"
        case (.de, .calendarUnwatched): return "Ungesehen"
        case (.pt, .calendarUnwatched): return "Não assistidos"
        case (.ja, .calendarUnwatched): return "未視聴"

        case (.en, .librarySaved): return "Saved"
        case (.es, .librarySaved): return "Guardados"
        case (.fr, .librarySaved): return "Enregistrés"
        case (.de, .librarySaved): return "Gespeichert"
        case (.pt, .librarySaved): return "Salvos"
        case (.ja, .librarySaved): return "保存済み"

        case (.en, .libraryContinueWatching): return "Continue Watching"
        case (.es, .libraryContinueWatching): return "Seguir viendo"
        case (.fr, .libraryContinueWatching): return "Reprendre la lecture"
        case (.de, .libraryContinueWatching): return "Weiterschauen"
        case (.pt, .libraryContinueWatching): return "Continuar assistindo"
        case (.ja, .libraryContinueWatching): return "視聴を続ける"

        case (.en, .libraryDownloads): return "Downloads"
        case (.es, .libraryDownloads): return "Descargas"
        case (.fr, .libraryDownloads): return "Téléchargements"
        case (.de, .libraryDownloads): return "Downloads"
        case (.pt, .libraryDownloads): return "Downloads"
        case (.ja, .libraryDownloads): return "ダウンロード"

        case (.en, .authLogIn): return "Log in"
        case (.es, .authLogIn): return "Iniciar sesión"
        case (.fr, .authLogIn): return "Se connecter"
        case (.de, .authLogIn): return "Anmelden"
        case (.pt, .authLogIn): return "Entrar"
        case (.ja, .authLogIn): return "ログイン"

        case (.en, .authSignUp): return "Sign up"
        case (.es, .authSignUp): return "Registrarse"
        case (.fr, .authSignUp): return "Créer un compte"
        case (.de, .authSignUp): return "Registrieren"
        case (.pt, .authSignUp): return "Criar conta"
        case (.ja, .authSignUp): return "新規登録"

        case (.en, .authContinueGuest): return "Continue as Guest"
        case (.es, .authContinueGuest): return "Continuar como invitado"
        case (.fr, .authContinueGuest): return "Continuer en invité"
        case (.de, .authContinueGuest): return "Als Gast fortfahren"
        case (.pt, .authContinueGuest): return "Continuar como visitante"
        case (.ja, .authContinueGuest): return "ゲストとして続行"
        }
    }
}
