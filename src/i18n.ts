// Text of the app's own windows, in the languages plMail ships:
// English, German, French and Pirate English (plMail's `en_PI`).
// The tray, the menu bar, the toasts and the errors are translated in src-tauri/src/i18n.rs.

export type Lang = "en" | "de" | "fr" | "pi";

export const LANGUAGES: { code: Lang; label: string }[] = [
  { code: "en", label: "English" },
  { code: "de", label: "Deutsch" },
  { code: "fr", label: "Français" },
  { code: "pi", label: "Pirate English" },
];

type Entry = Record<Lang, string>;

const T: Record<string, Entry> = {
  "settings.title_first": { en: "Welcome", de: "Willkommen", fr: "Bienvenue", pi: "Ahoy, matey" },
  "settings.title": { en: "Client settings", de: "Client-Einstellungen", fr: "Paramètres du client", pi: "Ship's settings" },
  "settings.lead_first": {
    en: "Connect this client to your pl_mail server to get notifications and read your mail.",
    de: "Verbinde diesen Client mit deinem pl_mail-Server, um Benachrichtigungen zu erhalten und deine Mails zu lesen.",
    fr: "Connectez ce client à votre serveur pl_mail pour recevoir les notifications et lire vos mails.",
    pi: "Link this ship to yer pl_mail server to hear the bells and read yer mail.",
  },
  "settings.lead": {
    en: "Change the server address, the app password or the language.",
    de: "Ändere die Serveradresse, das App-Passwort oder die Sprache.",
    fr: "Modifiez l'adresse du serveur, le mot de passe d'application ou la langue.",
    pi: "Change the server address, the spare key or the tongue.",
  },
  "field.server": { en: "Server address", de: "Serveradresse", fr: "Adresse du serveur", pi: "Server address" },
  "field.password": { en: "App password", de: "App-Passwort", fr: "Mot de passe d'application", pi: "Spare key" },
  "field.password_saved": {
    en: "•••• saved (leave empty to keep it)",
    de: "•••• gespeichert (leer lassen, um es zu behalten)",
    fr: "•••• enregistré (laisser vide pour le garder)",
    pi: "•••• stashed (leave empty to keep it)",
  },
  "hint.before": { en: "In pl_mail: ", de: "In pl_mail: ", fr: "Dans pl_mail : ", pi: "In pl_mail: " },
  "hint.path": {
    en: "Settings → App passwords",
    de: "Einstellungen → App-Passwörter",
    fr: "Réglages → Mots de passe d'application",
    pi: "Settings → Spare keys",
  },
  "hint.after": {
    en: ", create one and copy it right away, it is shown only once.",
    de: ", lege eines an und kopiere es sofort, es wird nur einmal angezeigt.",
    fr: ", créez-en un et copiez-le tout de suite, il n'est affiché qu'une fois.",
    pi: ", forge one and copy it at once, it be shown but once.",
  },
  "advanced": { en: "Advanced options", de: "Erweiterte Optionen", fr: "Options avancées", pi: "Fancy options" },
  "field.interval": {
    en: "Check for new mail every",
    de: "Auf neue Mails prüfen alle",
    fr: "Vérifier les nouveaux mails toutes les",
    pi: "Scan the horizon every",
  },
  "unit.seconds": { en: "s", de: "s", fr: "s", pi: "s" },
  "field.push": {
    en: "Notify new mail instantly while the window is open (server push)",
    de: "Neue Mails sofort melden, solange das Fenster offen ist (Server-Push)",
    fr: "Signaler les nouveaux mails immédiatement quand la fenêtre est ouverte (push du serveur)",
    pi: "Ring the bell the moment a bottle lands, while the hatch be open (server push)",
  },
  "field.insecure": {
    en: "Accept a self-signed certificate",
    de: "Selbstsigniertes Zertifikat akzeptieren",
    fr: "Accepter un certificat auto-signé",
    pi: "Trust a home-forged certificate",
  },
  "field.start_in_tray": {
    en: "Start in the tray only, without opening the window",
    de: "Nur im Infobereich starten, ohne das Fenster zu öffnen",
    fr: "Démarrer uniquement dans la barre système, sans ouvrir la fenêtre",
    pi: "Start in the tray only, without opening the window",
  },
  "field.autostart": { en: "Start with Windows", de: "Mit Windows starten", fr: "Démarrer avec Windows", pi: "Set sail with Windows" },
  "field.mailto": {
    en: "Handle mailto: links (new message from other apps)",
    de: "mailto:-Links verarbeiten (neue Nachricht aus anderen Apps)",
    fr: "Gérer les liens mailto: (nouveau message depuis d'autres applications)",
    pi: "Handle mailto: links (new bottle from other ships)",
  },
  "mailto.hint": {
    en: "Windows asks you to pick the default mail app yourself, once.",
    de: "Windows lässt dich die Standard-Mail-App einmalig selbst wählen.",
    fr: "Windows vous demande de choisir vous-même l'application de messagerie par défaut, une seule fois.",
    pi: "Windows makes ye pick the default mail ship yerself, once.",
  },
  "btn.default_apps": {
    en: "Open Windows default apps",
    de: "Windows-Standard-Apps öffnen",
    fr: "Ouvrir les applications par défaut de Windows",
    pi: "Open Windows default apps",
  },
  "field.updates": {
    en: "Check for updates automatically (contacts github.com once a day)",
    de: "Automatisch nach Updates suchen (kontaktiert einmal täglich github.com)",
    fr: "Rechercher les mises à jour automatiquement (contacte github.com une fois par jour)",
    pi: "Check for updates automatically (calls on github.com once a day)",
  },
  "update.title_checking": { en: "Checking for updates…", de: "Suche nach Updates …", fr: "Recherche de mises à jour…", pi: "Scanning the horizon for new sails…" },
  "update.title_available": { en: "Update available", de: "Update verfügbar", fr: "Mise à jour disponible", pi: "A new version be ready" },
  "update.title_uptodate": { en: "You're up to date", de: "Du bist auf dem neuesten Stand", fr: "Vous êtes à jour", pi: "Ye be up to date" },
  "update.title_error": { en: "Update check failed", de: "Update-Suche fehlgeschlagen", fr: "Échec de la recherche de mises à jour", pi: "The update scouting failed" },
  "update.title_installing": { en: "Installing the update…", de: "Update wird installiert …", fr: "Installation de la mise à jour…", pi: "Hoisting the new version…" },
  "update.lead_available": {
    en: "plMail Desktop {version} is available (you have {current}).",
    de: "plMail Desktop {version} ist verfügbar (du hast {current}).",
    fr: "plMail Desktop {version} est disponible (vous avez la version {current}).",
    pi: "plMail Desktop {version} be ready (ye have {current}).",
  },
  "update.lead_portable": {
    en: "plMail Desktop {version} is available (you have {current}). This copy was not put in place by the installer, so download the new version from the release page.",
    de: "plMail Desktop {version} ist verfügbar (du hast {current}). Diese Kopie wurde nicht mit dem Installer installiert; lade die neue Version von der Release-Seite herunter.",
    fr: "plMail Desktop {version} est disponible (vous avez la version {current}). Cette copie n'a pas été installée par l'installeur : téléchargez la nouvelle version depuis la page de la release.",
    pi: "plMail Desktop {version} be ready (ye have {current}). This copy was not put in place by the installer, so fetch the new version from the release page.",
  },
  "update.lead_uptodate": {
    en: "plMail Desktop {current} is the latest version.",
    de: "plMail Desktop {current} ist die neueste Version.",
    fr: "plMail Desktop {current} est la dernière version.",
    pi: "plMail Desktop {current} be the latest version.",
  },
  "update.lead_installing": {
    en: "Downloading {version}. The application restarts by itself when it is done.",
    de: "{version} wird heruntergeladen. Die Anwendung startet danach von selbst neu.",
    fr: "Téléchargement de la version {version}. L'application redémarre toute seule ensuite.",
    pi: "Fetching {version}. The app restarts by itself when it be done.",
  },
  "update.notes": { en: "What's new", de: "Neuigkeiten", fr: "Nouveautés", pi: "What's new" },
  "update.install": { en: "Install and restart", de: "Installieren und neu starten", fr: "Installer et redémarrer", pi: "Install and restart" },
  "update.later": { en: "Later", de: "Später", fr: "Plus tard", pi: "Later" },
  "update.skip": { en: "Skip this version", de: "Diese Version überspringen", fr: "Ignorer cette version", pi: "Skip this version" },
  "update.open_page": { en: "Open the download page", de: "Download-Seite öffnen", fr: "Ouvrir la page de téléchargement", pi: "Open the download page" },
  "update.retry": { en: "Try again", de: "Erneut versuchen", fr: "Réessayer", pi: "Try again" },
  "field.language": { en: "Language", de: "Sprache", fr: "Langue", pi: "Tongue" },
  "lang.auto": { en: "Automatic (Windows)", de: "Automatisch (Windows)", fr: "Automatique (Windows)", pi: "Automatic (Windows)" },
  "btn.connect": { en: "Connect", de: "Verbinden", fr: "Se connecter", pi: "Set sail" },
  "btn.save": { en: "Save", de: "Speichern", fr: "Enregistrer", pi: "Save" },
  "btn.connecting": { en: "Connecting…", de: "Verbinde …", fr: "Connexion…", pi: "Sailing…" },
  "btn.test": { en: "Test notifications", de: "Benachrichtigungen testen", fr: "Tester les notifications", pi: "Test the bells" },

  "about.version": { en: "Version", de: "Version", fr: "Version", pi: "Version" },
  "about.text": {
    en: "A desktop client for pl_mail: your mailbox in a window of its own, with Windows notifications and the number of unread messages on the icon.",
    de: "Ein Desktop-Client für pl_mail: dein Postfach in einem eigenen Fenster, mit Windows-Benachrichtigungen und der Zahl ungelesener Nachrichten am Symbol.",
    fr: "Client de bureau pour pl_mail : votre messagerie dans une fenêtre dédiée, avec les notifications Windows et le nombre de messages non lus sur l'icône.",
    pi: "A desktop ship for pl_mail: yer mailbox in a window o' its own, with Windows bells and the count o' unread bottles on the icon.",
  },
  "about.muted": {
    en: "pl_mail is free software (AGPL-3.0) by karatektus. This client is independent of the project.",
    de: "pl_mail ist freie Software (AGPL-3.0) von karatektus. Dieser Client ist unabhängig vom Projekt.",
    fr: "pl_mail est un logiciel libre (AGPL-3.0) de karatektus. Ce client est indépendant du projet.",
    pi: "pl_mail be free software (AGPL-3.0) by karatektus. This ship sails independent o' the project.",
  },
  "about.link": { en: "See pl_mail on GitHub", de: "pl_mail auf GitHub ansehen", fr: "Voir pl_mail sur GitHub", pi: "See pl_mail on GitHub" },
  "history.link": { en: "See the activity", de: "Aktivität ansehen", fr: "Voir l'activité", pi: "Read the ship's log" },
  "history.title": { en: "Activity", de: "Aktivität", fr: "Activité", pi: "Ship's log" },
  "history.lead": {
    en: "What the application announced and ran into over the last month.",
    de: "Was die Anwendung im letzten Monat gemeldet und erlebt hat.",
    fr: "Ce que l'application a annoncé et rencontré depuis un mois.",
    pi: "What the lookout saw over the last moon.",
  },
  "history.all": { en: "All", de: "Alle", fr: "Tout", pi: "All" },
  "history.mail": { en: "Mail", de: "Mails", fr: "Courrier", pi: "Bottles" },
  "history.app": { en: "Application", de: "Anwendung", fr: "Application", pi: "Ship" },
  "history.today": { en: "Today", de: "Heute", fr: "Aujourd'hui", pi: "Today" },
  "history.yesterday": { en: "Yesterday", de: "Gestern", fr: "Hier", pi: "Yesterday" },
  "history.error": { en: "Check failed", de: "Prüfung fehlgeschlagen", fr: "Vérification impossible", pi: "Lookout blinded" },
  "history.attempts": { en: "({n} attempts)", de: "({n} Versuche)", fr: "({n} essais)", pi: "({n} tries)" },
  "history.restored": { en: "Back to normal", de: "Alles wieder in Ordnung", fr: "Retour à la normale", pi: "Calm seas again" },
  "history.update": { en: "Application updated", de: "Anwendung aktualisiert", fr: "Application mise à jour", pi: "Ship refitted" },
  "history.version": { en: "Version {version}", de: "Version {version}", fr: "Version {version}", pi: "Version {version}" },
  "history.empty": { en: "Nothing here yet.", de: "Noch nichts vorhanden.", fr: "Rien pour l'instant.", pi: "An empty log, matey." },
  "history.clear": { en: "Clear the history", de: "Verlauf löschen", fr: "Effacer l'historique", pi: "Burn the log" },
  "about.close": { en: "Close", de: "Schließen", fr: "Fermer", pi: "Close" },

  "unreachable.title": { en: "Server unreachable", de: "Server nicht erreichbar", fr: "Serveur injoignable", pi: "Server lost at sea" },
  "unreachable.lead": {
    en: "Could not open {host}.",
    de: "{host} konnte nicht geöffnet werden.",
    fr: "Impossible d'ouvrir {host}.",
    pi: "Could not reach {host}.",
  },
  "unreachable.tip1": {
    en: "Check your internet connection or VPN.",
    de: "Prüfe deine Internetverbindung oder das VPN.",
    fr: "Vérifiez votre connexion Internet ou le VPN.",
    pi: "Check yer internet connection or VPN.",
  },
  "unreachable.tip2": {
    en: "The server may be restarting: try again in a moment.",
    de: "Der Server startet vielleicht gerade neu: Versuche es gleich noch einmal.",
    fr: "Le serveur est peut-être en cours de redémarrage : réessayez dans un instant.",
    pi: "The server may be restarting: try again in a moment.",
  },
  "unreachable.tip3": {
    en: "If the address has changed, edit it in the settings.",
    de: "Hat sich die Adresse geändert, ändere sie in den Einstellungen.",
    fr: "Si l'adresse a changé, modifiez-la dans les paramètres.",
    pi: "If the address has changed, edit it in the settings.",
  },
  "unreachable.cert1": {
    en: "The server is running: only its certificate is the problem.",
    de: "Der Server läuft: Nur sein Zertifikat ist das Problem.",
    fr: "Le serveur fonctionne : seul son certificat pose problème.",
    pi: "The server be afloat: only its certificate be rotten.",
  },
  "unreachable.cert2": {
    en: "If it was just renewed, restart the web server or the reverse proxy so that it is used.",
    de: "Wurde es gerade erneuert, starte den Webserver oder den Reverse-Proxy neu, damit es verwendet wird.",
    fr: "S'il vient d'être renouvelé, redémarrez le serveur web ou le reverse proxy pour qu'il soit utilisé.",
    pi: "If it was just renewed, wake the web server or the reverse proxy so that it be used.",
  },
  "unreachable.cert3": {
    en: "If you signed it yourself, accept it in the advanced settings.",
    de: "Hast du es selbst signiert, akzeptiere es in den erweiterten Einstellungen.",
    fr: "Si vous l'avez signé vous-même, acceptez-le dans les options avancées.",
    pi: "If ye forged it yerself, trust it in the advanced settings.",
  },
  "unreachable.next": {
    en: "Next attempt in {seconds} s. Your mail will open by itself.",
    de: "Nächster Versuch in {seconds} s. Deine Mails öffnen sich von selbst.",
    fr: "Nouvel essai dans {seconds} s. Le courrier s'ouvrira tout seul.",
    pi: "Another try in {seconds} s. Yer bottles will open by themselves.",
  },
  "unreachable.trying": { en: "Trying to connect…", de: "Verbindungsversuch…", fr: "Tentative de connexion…", pi: "Hailin' the ship…" },
  "unreachable.retry": { en: "Try again", de: "Erneut versuchen", fr: "Réessayer", pi: "Try again" },
  "unreachable.settings": { en: "Edit settings", de: "Einstellungen ändern", fr: "Modifier les paramètres", pi: "Edit settings" },
};

let current: Lang = "en";

export function systemLanguage(): Lang {
  const code = (navigator.language || "en").toLowerCase();
  if (code.startsWith("de")) return "de";
  if (code.startsWith("fr")) return "fr";
  return "en";
}

export function isLang(value: string): value is Lang {
  return LANGUAGES.some((l) => l.code === value);
}

export function t(key: string, values: Record<string, string> = {}): string {
  const text = T[key]?.[current] ?? T[key]?.en ?? key;
  return Object.entries(values).reduce((acc, [k, v]) => acc.split(`{${k}}`).join(v), text);
}

/** The language dates and times are written in. */
export const locale = () => document.documentElement.lang;

/** Sets the language and rewrites every element marked with a data-i18n attribute. */
export function applyLanguage(lang: Lang) {
  current = lang;
  document.documentElement.lang = lang === "pi" ? "en" : lang;
  document.querySelectorAll<HTMLElement>("[data-i18n]").forEach((el) => {
    const key = el.dataset.i18n ?? "";
    el.textContent = t(key, el.dataset.i18nHost ? { host: el.dataset.i18nHost } : {});
  });
}
