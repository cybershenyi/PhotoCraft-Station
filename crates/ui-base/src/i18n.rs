//! UI localisation. Strings in code stay English and are the default lookup keys; the craft-i18n
//! catalogs map them to display text at render time. Command ids, menu paths used for logic, the
//! control channel, the CLI and MCP never see translated text, so agents and scripts are
//! unaffected. A string without a translation is shown in English, and a missing translation never
//! fails a build or a release. A few tests check named rows of the pinned catalogs, so moving
//! `craft-i18n.rev` to a commit that drops one fails that test until it is updated.
//!
//! The catalogs live in [storytold/craft-i18n](https://github.com/storytold/craft-i18n)
//! (`locales/<code>/common.tsv`, shared by the Crafting Apps, and `photocraft.tsv`), not in this
//! repository. `build.rs` embeds them from `CRAFT_I18N_DIR` (CI and releases check out the commit
//! in `craft-i18n.rev`); without it the build is English only. Lookup, fallback (PhotoCraft's rows
//! over shared ones), plural forms (CLDR) and language names are the `craft-i18n` crate's
//! (craft-libs). Which languages are offered, how the system locale picks one, reading direction
//! and `{name}` placeholders stay here.
//!
//! # Adding or changing a translation
//! In craft-i18n: add rows to `locales/<code>/photocraft.tsv` (its `docs/integration.md`). They
//! show here once `craft-i18n.rev` moves to a commit that has them. A feature PR here adds the
//! English only; `cargo xtask i18n-report` lists what each language lacks.
//!
//! # Adding a language
//! 1. craft-i18n gets `locales/<code>/photocraft.tsv` with its `@id language.name` row.
//! 2. Add one row to [`LANGUAGES`].
//!
//! That is all: the Preferences dropdown and the system-locale match pick it up from the registry.
//! A right-to-left language (Arabic, Hebrew, Persian, Urdu, see [`Lang::dir`]) also mirrors the
//! window's chrome (`text/direction.rs` in `photocraft-ui-egui`).
//!
//! # Looking strings up
//! - [`tr`]: a plain string. [`tr_ctx`]: when one English word needs different translations.
//! - [`tr_id`]: a command-id keyed string with the English label as fallback (menu items), so a
//!   translation survives rewording of the English text and can differ per command.
//! - [`trn`]: plural-aware (`{n}` is filled in). [`fmt`]: fill `{name}` placeholders after [`tr`];
//!   translators may reorder placeholders freely.

mod system;

#[cfg(any(test, feature = "testing"))]
pub use system::{as_on_web, with_system_tags};
pub use system::{decimal_separator, system_lang};

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::{LazyLock, OnceLock};

use craft_i18n::I18n;

include!(concat!(env!("OUT_DIR"), "/craft_i18n.rs"));

/// The embedded catalogs, offering exactly the languages in [`LANGUAGES`]. Built on first use; a
/// locale is parsed on its first lookup.
static I18N: LazyLock<I18n> = LazyLock::new(|| {
    let offered: Vec<&str> = LANGUAGES.iter().map(|l| l.code).collect();
    let (i18n, problems) = I18n::new(CRAFT_I18N, &offered);
    for problem in problems {
        log::warn!("interface catalogs: {problem}");
    }
    i18n
});

fn new_framework_i18n() -> craft::i18n::I18n {
    let offered: Vec<&str> = LANGUAGES.iter().map(|l| l.code).collect();
    craft::i18n::I18n::new(CRAFT_I18N, &offered).0
}

/// The same catalogs for the craft framework's components, which take their words from the
/// framework's own craft-i18n through the `Host`.
pub fn framework_i18n() -> &'static std::sync::Arc<craft::i18n::I18n> {
    static FRAMEWORK: LazyLock<std::sync::Arc<craft::i18n::I18n>> = LazyLock::new(|| std::sync::Arc::new(new_framework_i18n()));
    &FRAMEWORK
}

#[cfg(any(test, feature = "testing"))]
pub fn framework_i18n_in_number_region(tag: &str) -> craft::i18n::I18n {
    let i18n = new_framework_i18n();
    i18n.set_region(&craft::i18n::Region::from_tag(tag), craft::i18n::Digits::Latin);
    i18n
}

/// One UI language PhotoCraft offers, when its catalogs are embedded: what the app needs beyond
/// them. Its name and translations come from craft-i18n.
pub struct LangInfo {
    /// BCP 47 code, lowercase (`ja`, `zh-hans`, `pt-br`, `sr-latn`). Also the `interface.language`
    /// value and the craft-i18n locale.
    pub code: &'static str,
    /// Does the catalog cover every menu string? (`cargo xtask i18n-report` lists what it lacks)
    pub complete_menus: bool,
}

/// A script's reading direction.
pub use craft::i18n::Direction as Dir;

/// How many languages [`LANGUAGES`] lists.
const LANGUAGE_COUNT: usize = 39;

/// The registry. English first: it is the fallback and the source language. Plural forms follow
/// each language's CLDR rules (the craft-i18n crate).
pub static LANGUAGES: [LangInfo; LANGUAGE_COUNT] = [
    LangInfo { code: "en", complete_menus: false },
    LangInfo { code: "ja", complete_menus: true },
    LangInfo { code: "zh-hans", complete_menus: true },
    // Traditional Chinese in the vocabulary used in Taiwan; `zh-TW`, `zh-HK`, `zh-MO` and `zh-Hant-*`
    // locales all resolve here (see `candidates`).
    LangInfo { code: "zh-hant", complete_menus: true },
    LangInfo { code: "es", complete_menus: true },
    LangInfo { code: "ru", complete_menus: true },
    LangInfo { code: "uk", complete_menus: true },
    // Serbian (Latin script, Ekavian). `sr-RS`, `sr-Latn-*` and `sr_RS@latin` resolve here; so do
    // plain `sr` and Cyrillic `sr` locales, which read Latin rather than English (see `candidates`).
    // Saved as `sr` before the catalogs moved to craft-i18n (the engine migrates it).
    LangInfo { code: "sr-latn", complete_menus: true },
    // Bosnian (Latin script, Ijekavian). `bs-BA`, `bs-Latn-*` and `bs_BA.UTF-8` resolve here; so do
    // Cyrillic `bs` locales, which read Latin rather than English.
    LangInfo { code: "bs", complete_menus: true },
    LangInfo { code: "cs", complete_menus: true },
    LangInfo { code: "fr", complete_menus: true },
    LangInfo { code: "id", complete_menus: true },
    LangInfo { code: "ko", complete_menus: true },
    LangInfo { code: "pl", complete_menus: true },
    LangInfo { code: "de", complete_menus: true },
    // Brazilian Portuguese; `pt`, `pt-BR` and `pt-PT` locales all resolve here (see `candidates`).
    LangInfo { code: "pt-br", complete_menus: true },
    LangInfo { code: "el", complete_menus: true },
    // Dutch; `nl-NL` and `nl-BE` locales both resolve here.
    LangInfo { code: "nl", complete_menus: true },
    LangInfo { code: "it", complete_menus: true },
    // Hungarian: a count takes the singular noun ("3 réteg"), so both plural forms read the same.
    LangInfo { code: "hu", complete_menus: true },
    // Turkish; `tr`, `tr-TR` and `tr_TR` locales resolve here.
    LangInfo { code: "tr", complete_menus: true },
    // Azerbaijani (Latin script); regional and explicit Latin-script tags resolve here.
    LangInfo { code: "az", complete_menus: true },
    // Vietnamese; `vi-VN` resolves here.
    LangInfo { code: "vi", complete_menus: true },
    // Thai; `th`, `th-TH` and `th_TH.UTF-8` locales resolve here. Thai has no plural inflection.
    LangInfo { code: "th", complete_menus: true },
    // Hindi; `hi`, `hi-IN` locales resolve here.
    LangInfo { code: "hi", complete_menus: false },
    // Gujarati, Kannada, Malayalam and Odia; their regional tags (`gu-IN`, `kn_IN.UTF-8`) resolve here.
    LangInfo { code: "gu", complete_menus: false },
    LangInfo { code: "kn", complete_menus: false },
    LangInfo { code: "ml", complete_menus: false },
    LangInfo { code: "or", complete_menus: false },
    // Arabic (Modern Standard); `ar-SA`, `ar-EG` and the other regional locales resolve here. The
    // chrome mirrors right to left (`Lang::dir`), and egui lays each label out right to left.
    LangInfo { code: "ar", complete_menus: true },
    // Swedish; `sv-SE` and `sv-FI` locales resolve here.
    LangInfo { code: "sv", complete_menus: true },
    // Finnish; `fi-FI` resolves here (Swedish in Finland, `sv-FI`, stays Swedish). The partitive
    // singular follows any number but 1 ("1 taso", "2 tasoa").
    LangInfo { code: "fi", complete_menus: true },
    // Danish; `da-DK` and the other `da-*` locales resolve here.
    LangInfo { code: "da", complete_menus: true },
    // Norwegian Bokmål; `nb-NO`, and the macrolanguage `no` and Nynorsk `nn` from POSIX locales,
    // resolve here (see `candidates`).
    LangInfo { code: "nb", complete_menus: true },
    // Hebrew; `he-il` and `he_IL` resolve here. The chrome mirrors right to left (`Lang::dir`),
    // like Arabic. Its `two` plural form repeats `other`, as modern Hebrew software UI does.
    LangInfo { code: "he", complete_menus: true },
    // Urdu; written right to left like Arabic (`Lang::dir`).
    LangInfo { code: "ur", complete_menus: true },
    // Romanian; `ro-RO` and `ro-MD` resolve here.
    LangInfo { code: "ro", complete_menus: true },
    // Tamil; `ta-IN`, `ta-LK` and `ta_IN.UTF-8` resolve here.
    LangInfo { code: "ta", complete_menus: true },
    // Georgian: nouns stay singular after a numeral (`შრე: 5`, `5 შრე`), so both plural forms read
    // the same.
    LangInfo { code: "ka", complete_menus: true },
];

/// Languages the web build offers only while the host serves a font for their script: the bundled
/// fonts lack it and a browser offers no system fonts, so their labels would be boxes.
const WEB_NEEDS_SERVED_FONT: [&str; 4] = ["gu", "kn", "ml", "or"];

/// Whether the language `code` can be offered: always on the desktop; on the `web`, one of
/// [`WEB_NEEDS_SERVED_FONT`] only if its script's font is `served`. The language is resolved every
/// frame, so a saved or browser language takes over from English once the font manifest is read.
fn offered(code: &str, web: bool, served: impl FnOnce(&str) -> bool) -> bool {
    !web || !WEB_NEEDS_SERVED_FONT.contains(&code) || served(code)
}

/// Per language of [`LANGUAGES`], PhotoCraft's own catalog rows as written (escaped): (context,
/// source) to translation, read on first use ([`Lang::owns`]).
static OWN_ROWS: [OnceLock<HashMap<(&'static str, &'static str), &'static str>>; LANGUAGE_COUNT] = [const { OnceLock::new() }; LANGUAGE_COUNT];

/// A language the UI can be shown in: English, or one of [`LANGUAGES`] whose catalogs are
/// embedded.
#[derive(Clone, Copy)]
pub struct Lang {
    lang: craft_i18n::Lang,
    /// The catalogs it is looked up in: the embedded ones ([`I18N`]), or a test fixture's.
    catalogs: Option<&'static I18n>,
}

impl std::fmt::Debug for Lang {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Lang({})", self.code())
    }
}

impl PartialEq for Lang {
    fn eq(&self, other: &Self) -> bool {
        self.code() == other.code()
    }
}

impl Eq for Lang {}

impl Lang {
    pub const EN: Lang = Lang { lang: craft_i18n::Lang::EN, catalogs: None };

    fn i18n(self) -> &'static I18n {
        self.catalogs.unwrap_or_else(|| LazyLock::force(&I18N))
    }

    fn info(self) -> Option<&'static LangInfo> {
        let code = self.code();
        LANGUAGES.iter().find(|l| l.code == code)
    }

    pub fn code(self) -> &'static str {
        self.i18n().code(self.lang)
    }

    /// A language by its exact code (any case): one of [`LANGUAGES`] whose catalogs are embedded
    /// and that this build can draw ([`offered`]).
    pub fn from_code(code: &str) -> Option<Lang> {
        let info = LANGUAGES.iter().find(|l| l.code.eq_ignore_ascii_case(code))?;
        if !offered(info.code, system::on_web(), |code| photocraft_text::served::fallback_for_language(code).is_some()) {
            return None;
        }
        I18N.from_code(info.code).map(|lang| Lang { lang, catalogs: None })
    }

    /// Resolve the `interface.language` preference: a language code, or `auto` (and anything
    /// unknown, e.g. a code from a newer version) to follow the system locale.
    pub fn from_pref(pref: &str) -> Lang {
        if pref.eq_ignore_ascii_case("auto") {
            return system_lang();
        }
        Lang::from_code(pref).or_else(|| lang_from_tag(pref)).unwrap_or_else(system_lang)
    }

    /// Every language the interface can be shown in: [`LANGUAGES`] in order, those whose catalogs
    /// are embedded (English alone in a build without craft-i18n).
    pub fn all() -> impl Iterator<Item = Lang> {
        LANGUAGES.iter().filter_map(|l| Lang::from_code(l.code))
    }

    /// Pin the frequently used languages, then sort the rest by native name.
    pub fn for_picker() -> Vec<Lang> {
        let mut languages: Vec<_> = Lang::all().collect();
        languages.sort_by_cached_key(|l| (match l.code() {
            "zh-hans"=>0, "zh-hant"=>1, "en"=>2, _=>3,
        }, name_sort_key(l.name())));
        languages
    }

    /// The language's name in itself (its `@id language.name` row), shown in the Preferences
    /// dropdown.
    pub fn name(self) -> &'static str {
        self.i18n().name(self.lang)
    }

    /// Does this language's catalog claim to cover every menu string and `tl!` literal?
    pub fn complete_menus(self) -> bool {
        self.info().is_some_and(|l| l.complete_menus)
    }

    /// The language's reading direction.
    pub fn dir(self) -> Dir {
        craft::i18n::direction(self.code())
    }

    /// Whether `translated`, the lookup's text for (`context`, `source`), comes from PhotoCraft's
    /// own catalog (`photocraft.tsv`, not the shared `common.tsv`). The shared catalog's `@id` rows
    /// are keyed by the other apps' command ids, which can name another command, so command-id
    /// lookups ask this; every `@id` row PhotoCraft had is in its own catalog. Comparing the text,
    /// not only the key, keeps a shared row out when craft-i18n skipped a malformed own row. A test
    /// fixture has no shared catalog: its rows are its own.
    fn owns(self, context: &str, source: &str, translated: &str) -> bool {
        if let Some(fixture) = self.catalogs {
            return fixture.get(self.lang, context, source) == Some(translated);
        }
        let code = self.code();
        let Some(slot) = LANGUAGES.iter().position(|l| l.code == code).and_then(|i| OWN_ROWS.get(i)) else { return false };
        let rows: &HashMap<(&str, &str), &str> = slot.get_or_init(|| {
            app_catalog(code)
                .lines()
                .filter(|l| !l.starts_with('#'))
                .filter_map(|l| {
                    let mut columns = l.split('\t');
                    Some(((columns.next()?, columns.next()?), columns.next()?))
                })
                .collect()
        });
        let escape = |s: &str| s.replace('\\', "\\\\").replace('\n', "\\n").replace('\t', "\\t");
        rows.get(&(escape(context).as_str(), escape(source).as_str())).is_some_and(|own| *own == escape(translated))
    }
}

impl Lang {
    /// The embedded catalog texts this language reads, the shared one then PhotoCraft's; none for
    /// English. For checks that the interface fonts draw every translation.
    #[cfg(any(test, feature = "testing"))]
    pub fn catalog_texts(self) -> impl Iterator<Item = &'static str> {
        let code = self.code();
        CRAFT_I18N.iter().filter(move |(c, ..)| c.eq_ignore_ascii_case(code)).flat_map(|(_, shared, app)| [*shared, *app])
    }
}

/// PhotoCraft's own embedded catalog text (`photocraft.tsv`) in the locale `code`; empty when
/// there is none.
fn app_catalog(code: &str) -> &'static str {
    CRAFT_I18N.iter().find(|(c, ..)| c.eq_ignore_ascii_case(code)).map_or("", |(_, _, app)| *app)
}

/// Whether this build embeds the craft-i18n catalogs (`CRAFT_I18N_DIR` was set). Without them the
/// interface is English only; tests that need a translation skip with a note.
pub fn catalogs_embedded() -> bool {
    !CRAFT_I18N.is_empty()
}

/// `name` lowercased with the Latin accents that occur in language names folded away, so a
/// byte-wise sort reads alphabetically. Other scripts are left as they are.
fn name_sort_key(name: &str) -> String {
    name.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' | 'č' => 'c',
            'è'..='ë' | 'ē' | 'ě' | 'ę' | 'ế' | 'ệ' => 'e',
            'ì'..='ï' | 'ī' => 'i',
            'ñ' | 'ń' | 'ň' => 'n',
            'ò'..='ö' | 'ø' | 'ő' => 'o',
            'ś' | 'š' => 's',
            'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
            'ý' | 'ÿ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            c => c,
        })
        .collect()
}

/// Candidate language codes for a locale tag, most specific first: `zh_TW.UTF-8` →
/// `zh-tw`, `zh-hant`, `zh`.
fn candidates(tag: &str) -> Vec<String> {
    let base = tag.split(['.', '@']).next().unwrap_or("").replace('_', "-").to_ascii_lowercase();
    let parts: Vec<&str> = base.split('-').filter(|p| !p.is_empty()).collect();
    let Some(&primary) = parts.first() else { return Vec::new() };
    let mut out = Vec::new();
    for n in (1..=parts.len()).rev() {
        out.push(parts[..n].join("-"));
    }
    if primary == "zh" && !parts.iter().any(|p| matches!(*p, "hans" | "hant")) {
        // Chinese by region when no script is given.
        let script = if parts.iter().any(|p| matches!(*p, "tw" | "hk" | "mo")) { "zh-hant" } else { "zh-hans" };
        out.insert(out.len() - 1, script.to_string());
    }
    if primary == "pt" && !out.iter().any(|c| c == "pt-br") {
        // The only Portuguese catalog is Brazilian; other regions use it rather than English.
        out.insert(out.len() - 1, "pt-br".to_string());
    }
    if primary == "sr" && !out.iter().any(|c| c == "sr-latn") {
        // The only Serbian catalog is Latin (`sr-latn`). Plain, regional (`sr-RS`, `sr-ME`) and
        // Cyrillic (`sr-Cyrl-RS`) tags read it rather than English, as when it was PhotoCraft's
        // `sr` catalog; craft-i18n's own matching never takes `sr` to a script it doesn't name.
        out.insert(out.len() - 1, "sr-latn".to_string());
    }
    if matches!(primary, "no" | "nn") && !out.iter().any(|c| c == "nb") {
        // The only Norwegian catalog is Bokmål; the macrolanguage code and Nynorsk use it rather
        // than English.
        out.insert(out.len() - 1, "nb".to_string());
    }
    if primary == "iw" && !out.iter().any(|c| c == "he") {
        // Legacy ISO 639-1 code for Hebrew maps to `he`.
        out.push("he".to_string());
    }
    out
}

/// The registered language for a locale tag such as `ja_JP.UTF-8`, `ja-JP`, `zh-TW`; `None` if
/// the language isn't supported. `C`/`POSIX` mean English.
pub fn lang_from_tag(tag: &str) -> Option<Lang> {
    let cands = candidates(tag);
    if matches!(cands.first().map(String::as_str), Some("c" | "posix")) {
        return Some(Lang::EN);
    }
    cands.iter().find_map(|c| Lang::from_code(c))
}

thread_local! {
    // Independent app/test threads must not change each other's drawing language.
    static CURRENT: Cell<Lang> = const { Cell::new(Lang::EN) };
}

/// Set the UI language for drawing (the shell calls this once per frame from the preference), so
/// widgets can translate without every call site carrying a language around.
pub fn set_current(lang: Lang) {
    CURRENT.set(lang);
}

/// The language the UI is drawn in.
pub fn current() -> Lang {
    CURRENT.get()
}

type LangEntries<K, V> = std::collections::HashMap<(&'static str, usize, K), V>;

/// Values built for a language and a caller-provided key. Catalog identity keeps test and
/// preview catalogs separate even when they use the same language code.
pub struct LangCache<K, V> {
    entries: std::sync::OnceLock<std::sync::Mutex<LangEntries<K, V>>>,
}

impl<K: Eq + std::hash::Hash, V: Clone> Default for LangCache<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Eq + std::hash::Hash, V: Clone> LangCache<K, V> {
    pub const fn new() -> Self {
        Self { entries: std::sync::OnceLock::new() }
    }

    pub fn get_or_build(&self, key: K, build: impl FnOnce() -> V) -> V {
        let lang = current();
        let catalog = std::ptr::from_ref(lang.i18n()) as usize;
        let mut entries =
            self.entries.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new())).lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        entries.entry((lang.code(), catalog, key)).or_insert_with(build).clone()
    }
}

/// Names the language and catalog the UI is drawn in now, for a cache whose values hold translated text: equal keys
/// mean equal text. Catalog identity keeps test and preview catalogs apart even under one language code, as
/// [`LangCache::get_or_build`] does.
pub fn current_key() -> (&'static str, usize) {
    let lang = current();
    (lang.code(), std::ptr::from_ref(lang.i18n()) as usize)
}

/// Temporarily draw in another language, restoring the previous one even on unwinding.
/// Preferences previews use this without changing the saved setting or other dialogs.
pub fn with_language<R>(lang: Lang, draw: impl FnOnce() -> R) -> R {
    let _restore = language_scope(lang);
    draw()
}

/// Keep the language active until this guard is dropped on the drawing thread.
#[must_use]
pub fn language_scope(lang: Lang) -> impl Drop {
    struct Restore {
        previous: Lang,
        _thread: std::marker::PhantomData<std::rc::Rc<()>>,
    }
    impl Drop for Restore {
        fn drop(&mut self) {
            set_current(self.previous);
        }
    }
    let restore = Restore { previous: current(), _thread: std::marker::PhantomData };
    set_current(lang);
    restore
}

/// Record the language before startup installs fonts, or report a later change to the caller.
pub fn set_context_language(ctx: &egui::Context, language: &str) -> bool {
    set_current(Lang::from_pref(language));
    record_context_language(ctx)
}

/// Records the current language as the one `ctx`'s fonts are installed for; whether it was another one before.
pub fn record_context_language(ctx: &egui::Context) -> bool {
    let lang = current();
    let id = egui::Id::unique("photocraft-ui-language");
    let changed = ctx.data(|data| data.get_temp::<Lang>(id) != Some(lang));
    if changed {
        ctx.data_mut(|data| data.insert_temp(id, lang));
    }
    changed
}

/// Does `lang` have a catalog entry for this plain string? (English never does: it is the source.)
pub fn has(lang: Lang, s: &str) -> bool {
    lang.i18n().get(lang.lang, "", s).is_some()
}

/// Builds what the first frame reads from the catalogs ahead of it: the index, the rows of
/// `language` (the `interface.language` preference) and the names the language menu lists. The
/// desktop app runs it on a background thread while its window opens (`warm.rs` in `photocraft-ui-egui`).
#[cfg(not(target_arch = "wasm32"))]
pub fn warm(language: &str) {
    let lang = Lang::from_pref(language);
    let _ = tr(lang, "File");
    let framework = framework_i18n();
    for l in framework.languages() {
        let _ = framework.name(l);
    }
    if let Some(l) = framework.from_code(lang.code()) {
        let _ = framework.t(l, "File");
    }
}

/// Translate an English UI string into the current language ([`tr`] with [`current`]).
pub fn t(s: &str) -> &str {
    if s == "Workspace" && current().code().starts_with("zh") { return if current().code()=="zh-hant" {"工作區"} else {"工作区"}; }
    tr(current(), s)
}

/// Translate an English UI string; unknown strings come back unchanged.
pub fn tr(lang: Lang, s: &str) -> &str {
    match s {
        "Essentials" => return match lang.code() {
            "zh-hans" => "PhotoCraft Station 基本功能", "zh-hant" => "PhotoCraft Station 基本功能",
            "ja" => "PhotoCraft Station 基本機能", _ => "PhotoCraft Station Essentials",
        },
        "PhotoCraft Essentials" => return match lang.code() {
            "zh-hans" | "zh-hant" => "PhotoCraft 基本功能", "ja" => "PhotoCraft 基本機能", _ => s,
        },
        _ => {}
    }
    if matches!(lang.code(), "zh-hans" | "zh-hant") {
        let translated = match s {
            "Layer Cleanup" => ("图层清理", "圖層清理"),
            "Duplicate Group…" | "Duplicate Group..." => ("复制组…", "複製群組…"),
            "Lock Group" => ("锁定组", "鎖定群組"),
            "Unlock Group" => ("解锁组", "解鎖群組"),
            "Hide Group" => ("隐藏组", "隱藏群組"),
            "Show Group" => ("显示组", "顯示群組"),
            "New Artboard" => ("新建画板", "新增工作區域"),
            "New Artboard…" => ("新建画板…", "新增工作區域…"),
            "Artboard from Group" => ("从组创建画板", "從群組建立工作區域"),
            "Copy CSS" => ("复制 CSS", "複製 CSS"),
            "Copy Shape Attributes" => ("复制形状属性", "複製形狀屬性"),
            "Paste Shape Attributes" => ("粘贴形状属性", "貼上形狀屬性"),
            "Enable Layer Effects" => ("启用图层效果", "啟用圖層效果"),
            "Disable Layer Effects" => ("停用图层效果", "停用圖層效果"),
            "Merge Clipping Mask" => ("合并剪贴蒙版", "合併剪裁遮色片"),
            "Auto Layout" => ("自动布局", "自動佈局"),
            _ => ("", ""),
        };
        if !translated.0.is_empty() {
            return if lang.code() == "zh-hans" { translated.0 } else { translated.1 };
        }
    }
    if lang.code()=="zh-hans" {
        match s{
            "Cancel current edits"=>return "取消文字编辑","Commit any current edits"=>return "确认文字编辑",
            "Create Warped Text"=>return "文字变形…","Remove Background"=>return "移除背景","Select Subject"=>return "选择主体",
            "Edit Contents"=>return "编辑内容","Convert to Layers"=>return "转换为图层","Rasterize Smart Object"=>return "栅格化智能对象",
            "Convert to Shape"=>return "转换为形状","Convert to Paragraph Text"=>return "转换为段落文本",
            "Convert to Point Text"=>return "转换为点文本","Warp Text…"|"Warp Text..."=>return "文字变形…",
            "Rasterize Type Layer"|"Rasterize Type"=>return "栅格化文字图层",
            "Graphic and Web"=>return "图形与 Web","Motion"=>return "动感",
            "Author Recommended Layout"=>return "作者推荐位置","Painting"=>return "绘画","Photography"=>return "摄影","Pixel Art"=>return "像素画","Reset {}"=>return "重置{}",
            "Prev"=>return "上一项","Next"=>return "下一项","Station blank start"=>return "启动时使用空白文字图层",
            "RGB Color"=>return "RGB 颜色","8 Bits/Channel"=>return "8 位/通道","Pixels"=>return "像素","Radius"=>return "半径",
            "About {app}"=>return "关于 {app}", "Hide {app}"=>return "隐藏 {app}", "Quit {app}"=>return "退出 {app}",
            "Sync with System"=>return "跟随系统", "Next Mode"=>return "切换到下一模式",
            "Ungroup Layers"=>return "取消图层编组","Convert to Smart Object"=>return "转换为智能对象",
            "As Typed"=>return "按原样","CPU Rendering"=>return "CPU 渲染", _=>{}
        }
    }
    if lang.code()=="ja" {
        match s{"About {app}"=>return "{app} について","Hide {app}"=>return "{app} を隠す","Quit {app}"=>return "{app} を終了",_=>{}}
    }
    lang.i18n().t(lang.lang, s)
}

/// Like [`tr`], for an English string that needs a disambiguating `context`.
pub fn tr_ctx<'a>(lang: Lang, context: &str, s: &'a str) -> &'a str {
    lang.i18n().tc(lang.lang, context, s)
}

/// The action word of a Search row ("Open", "Select") under the `palette` context, with no fallback
/// to the plain row: that row translates the same English word as a menu title ("Select" is the
/// Select menu's), a noun in many languages. A language without the `palette` row shows the English
/// word.
pub fn tr_action(lang: Lang, s: &str) -> &str {
    lang.i18n().get(lang.lang, "palette", s).unwrap_or(s)
}

/// A string keyed by its command id, falling back to the translation of the English `label`. Only
/// PhotoCraft's own `@id` rows count ([`own_id`]).
pub fn tr_id<'a>(lang: Lang, id: &str, label: &'a str) -> &'a str {
    if own_id(lang, id, label) { lang.i18n().tid(lang.lang, id, label) } else { tr(lang, label) }
}

/// Whether `lang` has PhotoCraft's own `@id` row for `id` ([`Lang::owns`]: command ids are each
/// app's own) and it keeps the `{placeholders}` and trailing `…` of the English `label`. craft-i18n
/// can't check that, because an `@id` row's source is the id, so a row that doesn't is skipped
/// here and the label's translation shows instead.
fn own_id(lang: Lang, id: &str, label: &str) -> bool {
    lang.i18n().get(lang.lang, "@id", id).is_some_and(|translated| lang.owns("@id", id, translated) && same_shape(translated, label))
}

/// Whether `translated` has the `{placeholders}` (in any order) and the trailing `…` of `english`,
/// the check craft-i18n makes on every row whose source is English text, and no `{` left open or
/// `}` without its `{`.
fn same_shape(translated: &str, english: &str) -> bool {
    let placeholders = |text: &str| -> Option<Vec<String>> {
        let mut names = text.split('{').skip(1).map(|p| p.split_once('}').map(|(name, _)| name.to_owned())).collect::<Option<Vec<_>>>()?;
        if text.matches('}').count() != names.len() {
            return None;
        }
        names.sort_unstable();
        Some(names)
    };
    translated.ends_with('…') == english.ends_with('…') && placeholders(translated).is_some_and(|names| Some(names) == placeholders(english))
}

/// Fill `{name}` placeholders. Unknown placeholders are left as written, and so is a value that looks like one: a file
/// may be called `{error}.png` (#30093).
pub fn fmt(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((before, from)) = rest.split_once('{') {
        out.push_str(before);
        let filled = args.iter().find_map(|(name, value)| Some((value, from.strip_prefix(name)?.strip_prefix('}')?)));
        if let Some((value, after)) = filled {
            out.push_str(value);
            rest = after;
        } else {
            out.push('{');
            rest = from;
        }
    }
    out + rest
}

/// A plural-aware message: `one`/`other` are the English forms (with `{n}` where the count goes).
/// The form is the language's CLDR category; `{n}` is written in `0`–`9` without grouping or
/// isolate marks, as PhotoCraft always has.
pub fn trn(lang: Lang, n: u64, one: &str, other: &str) -> String {
    lang.i18n().trn_plain(lang.lang, n, one, other)
}

/// A test language whose PhotoCraft catalog is `source` (catalog format), so tests of lookup code
/// don't depend on the embedded catalogs' wording. `code` picks the CLDR plural rules.
#[cfg(any(test, feature = "testing"))]
pub fn fixture_lang(code: &'static str, source: &'static str) -> Lang {
    let embedded: &'static craft_i18n::Embedded = Box::leak(Box::new([(code, "", source)]));
    let (i18n, _) = I18n::new(embedded, &[code]);
    let i18n: &'static I18n = Box::leak(Box::new(i18n));
    let lang = i18n.from_code(code).unwrap_or(craft_i18n::Lang::EN);
    Lang { lang, catalogs: Some(i18n) }
}

/// For a test that needs the embedded catalogs: `false`, with a note, when none were embedded
/// (`CRAFT_I18N_DIR` unset), so the test can skip; the interface is then English only.
#[cfg(any(test, feature = "testing"))]
pub fn needs_catalogs() -> bool {
    if !catalogs_embedded() {
        eprintln!("skipped: built without craft-i18n (set CRAFT_I18N_DIR to a craft-i18n checkout); the interface is English only");
    }
    catalogs_embedded()
}

#[cfg(test)]
mod tests;


/// Station additions, falling back to the embedded PhotoCraft language catalogs.
pub fn station(text:&str)->&str{
    let lang=current();
    let key=lang.code();
    if key=="zh-hans" {return text;}
    match text {
        "完成并退出"=>if key=="zh-hant"{"完成並退出"}else{tr(lang,"Done and exit")},
        "退出后可使用其他工具"=>if key=="zh-hant"{"退出後可使用其他工具"}else{tr(lang,"Exit to use other tools")},
        "关闭“{name}”时，是否一起关闭仍在编辑的 {count} 个智能对象文档？"=>if key=="zh-hant"{"關閉「{name}」時，是否一起關閉仍在編輯的 {count} 個智慧型物件文件？"}else{tr(lang,"Close the open Smart Object documents ({count}) along with “{name}”?")},
        "只关闭当前文档"=>if key=="zh-hant"{"只關閉目前文件"}else{tr(lang,"Close this document only")},
        "一起关闭"=>if key=="zh-hant"{"一起關閉"}else{tr(lang,"Close together")},
        "关闭文档"=>if key=="zh-hant"{"關閉文件"}else{tr(lang,"Close document")},
        "视图设置"=>if key=="zh-hant"{"檢視設定"}else{tr(lang,"View Settings")},
        "磁盘已用"=>if key=="zh-hant"{"磁碟已用"}else{tr(lang,"Disk used")},
        "可用"=>if key=="zh-hant"{"可用"}else{tr(lang,"Available")},
        "读取中…"=>if key=="zh-hant"{"讀取中…"}else{tr(lang,"Reading…")},
        "容量未知"=>if key=="zh-hant"{"容量未知"}else{tr(lang,"Capacity unknown")},
        "文件"=>if key=="zh-hant"{"檔案"}else{tr(lang,"File")},
        "磁盘文件大小 · PhotoCraft Station 进程 CPU 和常驻内存"=>if key=="zh-hant"{"磁碟檔案大小 · PhotoCraft Station CPU 和記憶體使用量"}else{tr(lang,"File size on disk · PhotoCraft Station CPU and memory usage")},
        "单曲循环"=>"Repeat one",
        "清空"=>"Clear",
        "存到原路径"=>"Save to source folder",
        "导出 PNG"=>"Export PNG",
        "上传头像"=>if key=="zh-hant"{"上傳頭像"}else{tr(lang,"Upload avatar")},
        "恢复默认头像"=>if key=="zh-hant"{"恢復預設頭像"}else{tr(lang,"Reset avatar")},
        "点击这里切换语言"=>match key {"zh-hant"=>"點此切換語言","ja"=>"ここで言語を変更","ko"=>"여기에서 언어 변경","fr"=>"Changer de langue ici","de"=>"Hier die Sprache ändern","es"=>"Cambiar idioma aquí","ru"=>"Здесь можно сменить язык","pt-br"=>"Alterar idioma aqui",_=>tr(lang,"Change language here")},
        "移除当前图"=>"Remove image",
        "只移除当前候选图，保留文件和任务记录"=>"Remove only this candidate and keep files and task history",
        "清空候选图，保留文件和任务记录"=>"Clear candidates and keep files and task history",
        "仅清空最近项目，不删除文件"=>"Clear recent items without deleting files",
        "列表循环"=>"Repeat all",
        "随机播放"=>"Shuffle",
        "火山方舟 Agent Plan"=>"Volcengine Ark Agent Plan",
        "百炼 Token Plan"=>"Model Studio Token Plan",
        "请用套餐专属密钥，仅限套餐允许的交互使用"=>"Use your plan’s dedicated API key only for interactions covered by the plan.",
        "选择接口与模型"=>"Choose endpoint and model",

        "粘贴模型 ID"=>"Paste model ID",
        "添加水印"=>"Add watermark",
        "连通性测试"=>"Test connection",
        "检查接口，不发起付费生图"=>"Check the endpoint without generating a paid image.",
        "连接测试仅验证套餐接口与密钥，不生成图片。"=>"The test checks the plan endpoint and key without generating an image.",
        "套餐不查询模型列表，首次生图时验证密钥与额度。"=>"This plan does not list models. Your key and quota are checked on first use.",
        "生成将按服务商标准计费"=>"Your provider’s standard rates apply.",
        "管理常用提示词"=>"Manage saved prompts",
        "管理常用提示词…"=>"Manage saved prompts…",
        "＋ 新增"=>"+ Add",
        "点击「新增」添加常用提示词"=>"Click Add to save a prompt.",
        "输入提示词"=>"Enter a prompt",
        "删除"=>"Delete",
        "保存"=>"Save",
        "保存时忽略空白和重复项"=>"Blank and duplicate entries are skipped when saving.",
        "剪切"=>"Cut",
        "审稿水印"=>"Review watermark",
        "显示在画布及 F10、F12 成品中。PSD 和单层导出保持原样。"=>"Shown on the canvas and in F10 and F12 exports. PSD files and individual layer exports stay unchanged.",
        "内置样式"=>"Presets",
        "极简文字"=>"Plain text",
        "审稿条"=>"Review strip",
        "月亮与星星"=>"Moon and stars",
        "水波线条"=>"Waves",
        "交付票据"=>"Delivery receipt",
        "裁切标记"=>"Crop marks",
        "轨道印记"=>"Orbit",
        "教学样本"=>"Teaching sample",
        "水印文字"=>"Watermark text",
        "平铺"=>"Tile",
        "右下角"=>"Bottom right",
        "白字"=>"White",
        "黑字"=>"Black",
        "自定义水印颜色"=>"Custom watermark color",
        "字号"=>"Font size",
        "不透明度"=>"Opacity",
        "旋转"=>"Rotation",
        "间距"=>"Spacing",
        "保存当前样式"=>"Save current style",
        "审稿水印样式"=>"Review watermark style",
        "导入样式"=>"Import style",
        "导出样式"=>"Export style",
        "删除样式"=>"Delete style",
        "已载入，点击保存当前样式可留在本机"=>"Loaded. Click Save current style to keep it on this device.",
        "无法读取，请选择从这里导出的 JSON 水印样式"=>"Choose a JSON style exported from this window.",
        "已导出当前样式"=>"Style exported",
        "保存失败，请选择可写入的目录"=>"Could not save. Choose a writable folder.",
        "请输入水印文字"=>"Enter watermark text.",
        "审稿水印暂支持一亿像素以内，请缩小图片或关闭水印"=>"Reduce the image to 100 MP or less, or turn off the review watermark.",
        "调节…"=>"Adjust…",
        "导出为"=>"Export As",
"开始创作"=>match key{"ja"=>"作成","ko"=>"만들기","fr"=>"Créer","de"=>"Erstellen","es"=>"Crear","pt-br"=>"Criar","ru"=>"Создать","zh-hant"=>"開始創作",_=>tr(lang,"Create")},
"选择厂商"=>match key{"ja"=>"プロバイダーを選択",_=>tr(lang,"Choose providers")},
"请先在 API 配置中添加图像接口"=>tr(lang,"Add an image provider in API settings first"),
"请先在 API 配置中添加模型"=>tr(lang,"Add a model in API settings first"),
"选择模型"=>match key{"ja"=>"モデルを選択","ko"=>"모델 선택","fr"=>"Choisir un modèle","de"=>"Modell auswählen","es"=>"Elegir modelo","pt-br"=>"Escolher modelo","ru"=>"Выбрать модель","zh-hant"=>"選擇模型",_=>tr(lang,"Choose a model")},
"使用当前画面或选区作为输入"=>match key{"ja"=>"現在の画像または選択範囲を使用","ko"=>"현재 이미지 또는 선택 영역 사용","fr"=>"Utiliser l’image ou la sélection","de"=>"Bild oder Auswahl verwenden","es"=>"Usar imagen o selección","pt-br"=>"Usar imagem ou seleção","ru"=>"Использовать изображение или выделение","zh-hant"=>"使用目前影像或選取範圍",_=>tr(lang,"Use current image or selection")},
"输入提示词，有选区时留空即移除选区内容。"=>match key{"ja"=>"プロンプトを入力。選択範囲の内容を削除するには空欄のままにします。",_=>tr(lang,"Enter a prompt or leave blank to remove the selected content.")},
"⌘ / Ctrl + 点按缩略图可多选"=>match key{"ja"=>"⌘ または Ctrl を押しながらクリックして複数選択",_=>tr(lang,"⌘ / Ctrl + click to select multiple images")},
"席"=>match key{"ja"=>"席","ko"=>"석","fr"=>"places","de"=>"Plätze","es"=>"puestos","pt-br"=>"lugares","ru"=>"мест","zh-hant"=>"席",_=>tr(lang,"seats")},
"星夜"=>match key{"ja"=>"星空",_=>tr(lang,"Starry night")},
"青瓷"=>match key{"ja"=>"青磁",_=>tr(lang,"Celadon")},
"琥珀"=>match key{"ja"=>"琥珀",_=>tr(lang,"Amber")},
"已选模型"=>match key{"ja"=>"選択中のモデル",_=>tr(lang,"Selected models")},
"已选图片"=>match key{"ja"=>"選択中の画像",_=>tr(lang,"Selected images")},
"当前图层候选"=>match key{"ja"=>"現在のレイヤーの候補",_=>tr(lang,"Layer variants")},
"本次会话"=>match key{"ja"=>"このセッションのタスク",_=>tr(lang,"Session tasks")},
"提交后可在这里查看结果、恢复选区或再次提交。"=>match key{"ja"=>"送信後はここで結果の表示、選択範囲の復元、再送信ができます。",_=>tr(lang,"View results, restore a selection or run a task again.")},
"清理…"=>match key{"ja"=>"消去…",_=>tr(lang,"Clear…")},
"仅移除任务记录"=>match key{"ja"=>"履歴のみ削除",_=>tr(lang,"Remove task history only")},
"同时删除该任务生成的图层"=>match key{"ja"=>"生成したレイヤーも削除",_=>tr(lang,"Also delete generated layers")},
"复制"=>match key{"ja"=>"コピー",_=>tr(lang,"Copy")},
"放大"=>match key{"zh-hant"=>"放大","ja"=>"拡大表示",_=>tr(lang,"Enlarge")},
"更多"=>match key{"zh-hant"=>"更多","ja"=>"その他",_=>tr(lang,"More")},
"视图"=>match key{"zh-hant"=>"視圖","ja"=>"表示",_=>tr(lang,"View")},
"底部单行"=>match key{"zh-hant"=>"底部單行","ja"=>"下部に一列",_=>tr(lang,"Single row")},
"双列"=>match key{"zh-hant"=>"雙列","ja"=>"2 列",_=>tr(lang,"Two columns")},
"大图"=>match key{"zh-hant"=>"大圖","ja"=>"大",_=>tr(lang,"Large")},
"小图"=>match key{"zh-hant"=>"小圖","ja"=>"小",_=>tr(lang,"Small")},
"缩略图与文档排列"=>match key{"zh-hant"=>"縮圖與文件排列","ja"=>"サムネイルとドキュメントの配置",_=>tr(lang,"Thumbnails and document layout")},
"左侧"=>match key{"zh-hant"=>"左側","ja"=>"左",_=>tr(lang,"Left")},
"右侧"=>match key{"zh-hant"=>"右側","ja"=>"右",_=>tr(lang,"Right")},
"底部"=>match key{"zh-hant"=>"底部","ja"=>"下",_=>tr(lang,"Bottom")},
"左右并排"=>match key{"zh-hant"=>"左右並排","ja"=>"左右に並べる",_=>tr(lang,"Side by side")},
"上下并排"=>match key{"zh-hant"=>"上下並排","ja"=>"上下に並べる",_=>tr(lang,"Stack vertically")},
"平铺所有"=>match key{"zh-hant"=>"平鋪所有","ja"=>"すべて並べる",_=>tr(lang,"Tile all")},
"合并标签"=>match key{"zh-hant"=>"合併標籤","ja"=>"タブにまとめる",_=>tr(lang,"Consolidate to tabs")},
"先框选要打码的区域"=>match key{"zh-hant"=>"請先框選要遮蔽的區域","ja"=>"先に隠す範囲を選択してください。",_=>tr(lang,"Select the area to redact first.")},
"请先打开文档"=>match key{"zh-hant"=>"請先開啟文件","ja"=>"先にドキュメントを開いてください。",_=>tr(lang,"Open a document first.")},
"一键打码设置"=>match key{"zh-hant"=>"一鍵打碼設定","ja"=>"モザイク設定",_=>tr(lang,"Redaction settings")},
"高斯模糊"=>match key{"zh-hant"=>"高斯模糊","ja"=>"ガウスぼかし",_=>tr(lang,"Gaussian blur")},
"马赛克"=>match key{"zh-hant"=>"馬賽克","ja"=>"モザイク",_=>tr(lang,"Mosaic")},
"磨砂玻璃"=>match key{"zh-hant"=>"磨砂玻璃","ja"=>"すりガラス",_=>tr(lang,"Frosted glass")},
"笑脸贴纸"=>match key{"zh-hant"=>"笑臉貼紙","ja"=>"笑顔",_=>tr(lang,"Smiley")},
"蜡笔涂鸦"=>match key{"zh-hant"=>"蠟筆塗鴉","ja"=>"クレヨン",_=>tr(lang,"Crayon")},
"墨镜贴纸"=>match key{"zh-hant"=>"墨鏡貼紙","ja"=>"サングラス",_=>tr(lang,"Sunglasses")},
"猫咪贴纸"=>match key{"zh-hant"=>"貓咪貼紙","ja"=>"猫",_=>tr(lang,"Cat")},
"波点"=>match key{"zh-hant"=>"圓點","ja"=>"水玉",_=>tr(lang,"Polka dots")},
"纯色遮挡"=>match key{"zh-hant"=>"純色遮擋","ja"=>"塗りつぶし",_=>tr(lang,"Solid color")},
"色块大小"=>match key{"zh-hant"=>"色塊大小","ja"=>"ブロックサイズ",_=>tr(lang,"Block size")},
"笔触间距"=>match key{"zh-hant"=>"筆觸間距","ja"=>"線の間隔",_=>tr(lang,"Stroke spacing")},
"波点间距"=>match key{"zh-hant"=>"圓點間距","ja"=>"水玉の間隔",_=>tr(lang,"Dot spacing")},
"模糊强度"=>match key{"zh-hant"=>"模糊強度","ja"=>"ぼかしの強さ",_=>tr(lang,"Blur strength")},
"颗粒强度"=>match key{"zh-hant"=>"顆粒強度","ja"=>"粒子の強さ",_=>tr(lang,"Grain strength")},
"贴纸大小"=>match key{"zh-hant"=>"貼紙大小","ja"=>"ステッカーサイズ",_=>tr(lang,"Sticker size")},
"底色"=>match key{"zh-hant"=>"底色","ja"=>"背景色",_=>tr(lang,"Background")},
"图案"=>match key{"zh-hant"=>"圖案","ja"=>"模様",_=>tr(lang,"Pattern")},
"效果示例 · 敏感信息建议使用纯色遮挡"=>match key{"zh-hant"=>"預覽 · 敏感資訊建議使用純色遮擋","ja"=>"プレビュー · 機密情報には塗りつぶしを推奨します",_=>tr(lang,"Preview · Use solid color for sensitive information.")},
"应用到选区"=>match key{"zh-hant"=>"套用至選區","ja"=>"選択範囲に適用",_=>tr(lang,"Apply to selection")},
"打码设置保存失败"=>match key{"zh-hant"=>"打碼設定儲存失敗","ja"=>"モザイク設定を保存できませんでした",_=>tr(lang,"Could not save redaction settings")},
"查看大图"=>match key{"ja"=>"拡大表示",_=>tr(lang,"Enlarge")},
"全部停止"=>match key{"ja"=>"すべて停止",_=>tr(lang,"Stop all")},
"勾选后参与发牌"=>match key{"ja"=>"このモデルを使用",_=>tr(lang,"Include this model")},
"取消任务"=>match key{"ja"=>"タスクをキャンセル",_=>tr(lang,"Cancel task")},
"再次提交"=>match key{"ja"=>"再送信",_=>tr(lang,"Retry")},
"替换卡面"=>match key{"ja"=>"カード画像を変更",_=>tr(lang,"Change card art")},
"替换模型"=>match key{"ja"=>"モデルを変更",_=>tr(lang,"Change model")},
"配置账户"=>match key{"ja"=>"アカウント設定",_=>tr(lang,"Account settings")},
"删除模型"=>match key{"ja"=>"モデルを削除","zh-hant"=>"刪除模型",_=>tr(lang,"Remove model")},
"翻回卡背"=>match key{"ja"=>"裏返す",_=>tr(lang,"Flip back")},
"选区预览"=>match key{"ja"=>"選択範囲のプレビュー",_=>tr(lang,"Selection preview")},
"实线   原选区"=>match key{"ja"=>"実線　元の選択範囲",_=>tr(lang,"Solid line   Selection")},
"点线   扩展外框"=>match key{"ja"=>"点線　拡張領域",_=>tr(lang,"Dotted line   Extension")},
"虚线   参考范围"=>match key{"ja"=>"破線　参照範囲",_=>tr(lang,"Dashed line   Reference")},
"生成预览"=>match key{"ja"=>"生成結果のプレビュー",_=>tr(lang,"Result preview")},
"适应窗口"=>match key{"ja"=>"ウィンドウに合わせる",_=>tr(lang,"Fit to window")},
"打开为新文档"=>if key=="ja"{"新規ドキュメントとして開く"}else{tr(lang,"Open as new document")},
"打开原图"=>match key{"ja"=>"元の画像を開く",_=>tr(lang,"Open original")},
"滚轮缩放 · 拖动平移 · 空格或 Esc 关闭"=>match key{"ja"=>"ホイールで拡大・縮小、ドラッグで移動、スペースか Esc で閉じる",_=>tr(lang,"Scroll to zoom · Drag to pan · Space or Esc to close")},
" ×  关闭 "=>match key{"ja"=>" ×  閉じる ",_=>tr(lang," ×  Close ")},
"常用提示词"=>match key{"ja"=>"保存したプロンプト",_=>tr(lang,"Saved prompts")},
"将选中或当前内容添加为常用提示词"=>match key{"ja"=>"選択部分または現在のプロンプトを保存",_=>tr(lang,"Save selection or current prompt")},
"移除常用提示词"=>match key{"ja"=>"保存したプロンプトを削除",_=>tr(lang,"Remove saved prompt")},
"保持原图构图和比例，仅修改选区内容。"=>match key{"ja"=>"元の構図と比率を保ち、選択範囲内だけを編集してください。",_=>tr(lang,"Preserve the composition and proportions. Edit only the selection.")},
"匹配周围光影、色调和纹理，边缘自然融合。"=>match key{"ja"=>"周囲の光、色、質感に合わせ、境界を自然になじませてください。",_=>tr(lang,"Match the surrounding light, color and texture, blending the edges naturally.")},
"保留人物五官和自然皮肤质感。"=>match key{"ja"=>"顔の特徴と自然な肌の質感を保ってください。",_=>tr(lang,"Preserve facial features and natural skin texture.")},
"火山方舟"=>match key{"ja"=>"Volcengine Ark",_=>tr(lang,"Volcengine Ark")},
"阿里云百炼"=>match key{"ja"=>"Alibaba Cloud Model Studio",_=>tr(lang,"Alibaba Cloud Model Studio")},
"OpenRouter 中转"=>match key{"ja"=>"OpenRouter 経由",_=>tr(lang,"Via OpenRouter")},
"OpenAI 兼容"=>match key{"ja"=>"OpenAI 互換",_=>tr(lang,"OpenAI compatible")},
"千问原生"=>match key{"ja"=>"Qwen ネイティブ",_=>tr(lang,"Qwen native")},
"使用兼容 OpenAI 的对话接口"=>match key{"ja"=>"OpenAI 互換チャット API を使用",_=>tr(lang,"Use an OpenAI-compatible chat API")},
"密钥仅在本次会话中使用"=>match key{"ja"=>"このセッションのみで使用",_=>tr(lang,"Key used for this session only")},
"此地址的密钥已移除"=>match key{"ja"=>"この接続先のキーを削除しました",_=>tr(lang,"Key removed for this endpoint")},
"参考单价 ¥ / 张"=>match key{"ja"=>"参考価格 ¥ / 枚",_=>tr(lang,"Estimated ¥ per image")},
"备选模型"=>match key{"ja"=>"代替モデル",_=>tr(lang,"Alternative models")},
"移除备选"=>match key{"ja"=>"候補から削除",_=>tr(lang,"Remove alternative")},
"请填写完整的 HTTPS 服务根地址"=>match key{"ja"=>"HTTPS ベース URL を入力してください",_=>tr(lang,"Enter the full HTTPS base URL")},
"请填写模型 ID"=>match key{"ja"=>"モデル ID を入力してください",_=>tr(lang,"Enter a model ID")},
"无法写入系统钥匙串，请检查访问权限"=>match key{"ja"=>"キーチェーンに保存できません。アクセス権を確認してください。",_=>tr(lang,"Cannot save to Keychain. Check access permissions.")},
"无法移除钥匙串中的密钥"=>match key{"ja"=>"キーチェーンから削除できませんでした",_=>tr(lang,"Could not remove the key from Keychain")},
"AI 生成式填充"=>match key{"ja"=>"生成塗りつぶし",_=>tr(lang,"AI Fill")},
"AI 移除"=>match key{"ja"=>"AI で削除",_=>tr(lang,"AI Remove")},
"内容识别填充"=>match key{"ja"=>"コンテンツに応じた塗りつぶし",_=>tr(lang,"Content-Aware Fill")},
"编辑透视文字"=>match key{"ja"=>"遠近変形したテキストを編集",_=>tr(lang,"Edit perspective text")},
"确认后沿用原图层的变换与文字样式"=>match key{"ja"=>"確定すると元の変形と書式が適用されます",_=>tr(lang,"Keep the layer transform and formatting when applying edits.")},
"原文档发生变化，未修改文字"=>match key{"ja"=>"ドキュメントが変更されたため、テキストは変更されませんでした",_=>tr(lang,"Document changed. Text was left intact.")},
"调色大师"=>match key{"ja"=>"カラーマスター",_=>tr(lang,"Color Master")},
"作为可编辑的调整图层组添加到当前文档"=>match key{"ja"=>"編集可能な調整レイヤーのグループとして追加します",_=>tr(lang,"Add an editable group of adjustment layers")},
"色温"=>match key{"ja"=>"色温度",_=>tr(lang,"Temperature")},
"色调"=>match key{"ja"=>"色かぶり補正",_=>tr(lang,"Tint")},
"自然饱和度"=>match key{"ja"=>"自然な彩度",_=>tr(lang,"Vibrance")},
"饱和度"=>match key{"ja"=>"彩度",_=>tr(lang,"Saturation")},
"色相"=>match key{"ja"=>"色相",_=>tr(lang,"Hue")},
"色彩浓度"=>match key{"ja"=>"色の濃さ",_=>tr(lang,"Color intensity")},
"明度"=>match key{"ja"=>"明度",_=>tr(lang,"Lightness")},
"亮度"=>match key{"ja"=>"明るさ",_=>tr(lang,"Brightness")},
"对比度"=>match key{"ja"=>"コントラスト",_=>tr(lang,"Contrast")},
"重置"=>match key{"ja"=>"リセット",_=>tr(lang,"Reset")},
"取消"=>match key{"ja"=>"キャンセル",_=>tr(lang,"Cancel")},
"确定"=>match key{"ja"=>"OK",_=>tr(lang,"OK")},
"添加调整组"=>match key{"ja"=>"調整グループを追加",_=>tr(lang,"Add adjustment group")},
"创建与管理组件"=>match key{"ja"=>"コンポーネントの作成と管理",_=>tr(lang,"Create and manage components")},
"请选择图层"=>match key{"ja"=>"レイヤーを選択してください",_=>tr(lang,"Select a layer")},
"普通图层"=>match key{"ja"=>"通常のレイヤー",_=>tr(lang,"Regular layer")},
"母版"=>match key{"ja"=>"マスター",_=>tr(lang,"Master")},
"实例"=>match key{"ja"=>"インスタンス",_=>tr(lang,"Instance")},
"创建组件母版"=>match key{"ja"=>"マスターを作成",_=>tr(lang,"Create master")},
"创建关联实例"=>match key{"ja"=>"リンクされたインスタンスを作成",_=>tr(lang,"Create linked instance")},
"推回母版"=>match key{"ja"=>"マスターに反映",_=>tr(lang,"Push to master")},
"从母版恢复"=>match key{"ja"=>"マスターから復元",_=>tr(lang,"Restore from master")},
"定位母版"=>match key{"ja"=>"マスターを選択",_=>tr(lang,"Locate master")},
"解除关联"=>match key{"ja"=>"リンクを解除",_=>tr(lang,"Detach")},
"编辑母版后，关联实例会同步更新。"=>match key{"ja"=>"マスターの編集内容はリンクされたインスタンスにも反映されます。",_=>tr(lang,"Editing the master also updates linked instances.")},
"自定义关键词"=>match key{"ja"=>"カスタムキーワード",_=>tr(lang,"Custom keywords")},
"先搜索字体，再输入想关联的关键词。"=>match key{"ja"=>"フォントを検索し、関連付ける語句を入力します。",_=>tr(lang,"Find a font, then enter a keyword.")},
"关键词"=>match key{"ja"=>"キーワード",_=>tr(lang,"Keyword")},
"字体家族"=>match key{"ja"=>"フォントファミリー",_=>tr(lang,"Font families")},
"浑厚 Plus"=>match key{"ja"=>"強く Plus",_=>tr(lang,"Strong Plus")},
"增厚当前文字笔画，保留可编辑文字。在智能滤镜中微调。"=>match key{"ja"=>"編集可能なまま字を太くします。スマートフィルターで微調整できます。",_=>tr(lang,"Thicken editable text. Fine-tune it in Smart Filters.")},
"左对齐"=>match key{"ja"=>"左揃え",_=>tr(lang,"Align left")},
"居中"=>match key{"ja"=>"中央揃え",_=>tr(lang,"Center")},
"右对齐"=>match key{"ja"=>"右揃え",_=>tr(lang,"Align right")},
"文字随输入横向延伸"=>match key{"ja"=>"入力に合わせて幅を変更",_=>tr(lang,"Expand width as you type")},
"按固定宽度换行，高度跟随内容"=>match key{"ja"=>"幅を固定し、折り返しに合わせて高さを変更",_=>tr(lang,"Wrap at a fixed width and fit height to content")},
"手动调整文本框宽度和高度"=>match key{"ja"=>"テキストボックスの幅と高さを手動で調整",_=>tr(lang,"Adjust frame width and height manually")},
"宽 "=>match key{"ja"=>"幅 ",_=>tr(lang,"W ")},
"高 "=>match key{"ja"=>"高さ ",_=>tr(lang,"H ")},
"PhotoCraft Station 图像编辑器"=>if key=="ja"{"PhotoCraft Station 画像エディター"}else{tr(lang,"PhotoCraft Station Image Editor")},
"开源桌面修图工具"=>if key=="ja"{"オープンソースのデスクトップ画像編集ツール"}else{tr(lang,"Open-source desktop photo editor")},
"基于"=>if key=="ja"{"ベース"}else{tr(lang,"Based on")},
"开发  ·  定制分支"=>if key=="ja"{"カスタム版"}else{tr(lang,"Custom edition")},
"构建时间"=>if key=="ja"{"ビルド日時"}else{tr(lang,"Built")},
"也可以将照片或 PSD 拖到此处"=>if key=="ja"{"写真や PSD をここにドロップして開く"}else{tr(lang,"Drop photos or PSDs here")},
"交付设置"=>if key=="ja"{"書き出し設定"}else{tr(lang,"Delivery settings")},
"今日归档"=>if key=="ja"{"今日の保存分"}else{tr(lang,"Today's archive")},
"常用文件夹"=>if key=="ja"{"固定フォルダー"}else{tr(lang,"Pinned folders")},
"＋ 固定"=>if key=="ja"{"＋ 固定する"}else{tr(lang,"＋ Pin")},
"在访达中显示"=>if key=="ja"{"Finder に表示"}else{tr(lang,"Show in Finder")},
"取消固定"=>if key=="ja"{"固定を解除"}else{tr(lang,"Unpin")},
"网格"=>if key=="ja"{"グリッド"}else{tr(lang,"Grid")},
"列表"=>if key=="ja"{"リスト"}else{tr(lang,"List")},
"缩略图"=>if key=="ja"{"サムネール"}else{tr(lang,"Thumbnails")},
"区域高度"=>if key=="ja"{"パネルの高さ"}else{tr(lang,"Height")},
"返图设置"=>if key=="ja"{"出力設定"}else{tr(lang,"Output")},
"按边缘细节自动对齐"=>if key=="ja"{"輪郭に合わせて自動整列"}else{tr(lang,"Align by edge detail")},
"转为智能对象"=>if key=="ja"{"スマートオブジェクトに変換"}else{tr(lang,"Convert to Smart Object")},
"高斯模糊 px"=>if key=="ja"{"ぼかし（ガウス）px"}else{tr(lang,"Gaussian blur (px)")},
"USM 锐化 %"=>if key=="ja"{"アンシャープマスク %"}else{tr(lang,"Unsharp mask %")},
"选区在画布外"=>if key=="ja"{"選択範囲がカンバスの外にあります"}else{tr(lang,"Selection outside canvas")},
"无"=>if key=="ja"{"なし"}else{tr(lang,"None")},
"小"=>if key=="ja"{"小"}else{tr(lang,"Small")},
"大"=>if key=="ja"{"大"}else{tr(lang,"Large")},
"扩展后"=>if key=="ja"{"拡張後"}else{tr(lang,"Expanded")},
"参考区域"=>if key=="ja"{"参照範囲"}else{tr(lang,"Reference area")},
"豆包 Seedream"=>if key=="ja"{"Doubao Seedream"}else{tr(lang,"Doubao Seedream")},
"千问 Image"=>if key=="ja"{"Qwen Image"}else{tr(lang,"Qwen Image")},
"腾讯混元"=>if key=="ja"{"Tencent Hunyuan"}else{tr(lang,"Tencent Hunyuan")},
"自定义中转"=>if key=="ja"{"カスタム接続"}else{tr(lang,"Custom endpoint")},
"打开为文档"=>if key=="ja"{"ドキュメントとして開く"}else{tr(lang,"Open as document")},
"置入当前文档"=>if key=="ja"{"現在のドキュメントに配置"}else{tr(lang,"Place in document")},
"预览"=>if key=="ja"{"プレビュー"}else{tr(lang,"Preview")},
"停止"=>if key=="ja"{"停止"}else{tr(lang,"Stop")},
"再试"=>if key=="ja"{"再試行"}else{tr(lang,"Retry")},
"恢复"=>if key=="ja"{"復元"}else{tr(lang,"Restore")},
"批量置入"=>if key=="ja"{"一括配置"}else{tr(lang,"Place selected")},
"作为同层候选"=>if key=="ja"{"同じレイヤーの候補にする"}else{tr(lang,"Place as alternatives")},
"取消多选"=>if key=="ja"{"選択を解除"}else{tr(lang,"Clear selection")},
"上一张"=>if key=="ja"{"前へ"}else{tr(lang,"Previous")},
"下一张"=>if key=="ja"{"次へ"}else{tr(lang,"Next")},
"等待提示词"=>if key=="ja"{"プロンプトを入力してください"}else{tr(lang,"Waiting for a prompt")},
"账户名称"=>if key=="ja"{"アカウント名"}else{tr(lang,"Account name")},
"申请密钥"=>if key=="ja"{"API キーを取得"}else{tr(lang,"Get key")},
"用量"=>if key=="ja"{"使用量"}else{tr(lang,"Usage")},
"余额与账单"=>if key=="ja"{"残高と請求"}else{tr(lang,"Balance and billing")},
"模型文档"=>if key=="ja"{"モデルの資料"}else{tr(lang,"Model docs")},
"价格"=>if key=="ja"{"料金"}else{tr(lang,"Pricing")},
"自定义接口 · 密钥和余额由中转服务商管理"=>if key=="ja"{"カスタム接続のキーと残高はサービス側で管理します"}else{tr(lang,"Manage keys and billing with the endpoint provider")},
"仅本次会话"=>if key=="ja"{"今回のみ"}else{tr(lang,"This session only")},
"已存入系统钥匙串"=>if key=="ja"{"キーチェーンに保存済み"}else{tr(lang,"Saved in Keychain")},
"API 密钥"=>if key=="ja"{"API キー"}else{tr(lang,"API key")},
"未配置或无法读取"=>if key=="ja"{"未設定または読み取り不可"}else{tr(lang,"Not set or unavailable")},
"输入 API 密钥"=>if key=="ja"{"API キーを入力"}else{tr(lang,"Enter API key")},
"••••••••••••   留空沿用已保存的密钥"=>if key=="ja"{"••••••••••••   空欄なら保存済みのキーを使用"}else{tr(lang,"••••••••••••   Leave blank to reuse saved key")},
"记住新密钥 · 系统钥匙串"=>if key=="ja"{"新しいキーをキーチェーンに保存"}else{tr(lang,"Save new key in Keychain")},
"显示"=>if key=="ja"{"表示"}else{tr(lang,"Show")},
"清除密钥"=>if key=="ja"{"キーを削除"}else{tr(lang,"Clear key")},
"忘记此地址的密钥"=>if key=="ja"{"この接続先のキーを削除"}else{tr(lang,"Forget key for this address")},
"模型名称或接入点 ID"=>if key=="ja"{"モデル名またはエンドポイント ID"}else{tr(lang,"Model name or endpoint ID")},
"添加到备选"=>if key=="ja"{"候補に追加"}else{tr(lang,"Add to list")},
"读取模型列表"=>if key=="ja"{"モデル一覧を取得"}else{tr(lang,"Load models")},
"恢复预设"=>if key=="ja"{"初期設定に戻す"}else{tr(lang,"Restore preset")},
"重置此账户的地址与模型"=>if key=="ja"{"このアカウントの接続先とモデルをリセット"}else{tr(lang,"Reset endpoint and model")},
"创建与管理组件…"=>if key=="ja"{"コンポーネントの作成と管理…"}else{tr(lang,"Create and manage components…")},
"调色大师…"=>if key=="ja"{"カラーマスター…"}else{tr(lang,"Color Master…")},
"生图任务"=>if key=="ja"{"画像生成タスク"}else{tr(lang,"Image tasks")},
"打开文档"=>if key=="ja"{"ドキュメントを開く"}else{tr(lang,"Open document")},

"主题"=>match key{"uk"=>"Тема","sr-latn"=>"Tema","bs"=>"Tema","cs"=>"Motiv","id"=>"Tema","pl"=>"Motyw","el"=>"Θέμα","nl"=>"Thema","it"=>"Tema","hu"=>"Téma","tr"=>"Tema","az"=>"Mövzu","vi"=>"Giao diện","th"=>"ธีม","hi"=>"थीम","ar"=>"المظهر","sv"=>"Tema","fi"=>"Teema","da"=>"Tema","nb"=>"Tema","he"=>"ערכת נושא","ur"=>"تھیم","ro"=>"Temă","ta"=>"தோற்றம்","ka"=>"თემა","ja"=>"テーマ","ko"=>"테마","fr"=>"Thème","de"=>"Design","es"=>"Tema","pt-br"=>"Tema","ru"=>"Тема","zh-hant"=>"主題",_=>tr(lang,"Theme")},
"主界面语言"=>match key{"uk"=>"Мова","sr-latn"=>"Jezik","bs"=>"Jezik","cs"=>"Jazyk","id"=>"Bahasa","pl"=>"Język","el"=>"Γλώσσα","nl"=>"Taal","it"=>"Lingua","hu"=>"Nyelv","tr"=>"Dil","az"=>"Dil","vi"=>"Ngôn ngữ","th"=>"ภาษา","hi"=>"भाषा","ar"=>"اللغة","sv"=>"Språk","fi"=>"Kieli","da"=>"Sprog","nb"=>"Språk","he"=>"שפה","ur"=>"زبان","ro"=>"Limbă","ta"=>"மொழி","ka"=>"ენა","ja"=>"言語","ko"=>"언어","fr"=>"Langue","de"=>"Sprache","es"=>"Idioma","pt-br"=>"Idioma","ru"=>"Язык","zh-hant"=>"介面語言",_=>tr(lang,"Language")},
"界面缩放"=>match key{"ja"=>"UI の倍率","ko"=>"UI 배율","fr"=>"Échelle","de"=>"Skalierung","es"=>"Escala","pt-br"=>"Escala","ru"=>"Масштаб","zh-hant"=>"介面縮放",_=>tr(lang,"UI scale")},
"跟随系统"=>match key{"ja"=>"システムに合わせる","ko"=>"시스템 설정","fr"=>"Système","de"=>"System","es"=>"Sistema","pt-br"=>"Sistema","ru"=>"Система","zh-hant"=>"跟隨系統",_=>tr(lang,"System")},
"AI 图像工具"=>match key{"uk"=>"Зображення ШІ","sr-latn"=>"AI slike","bs"=>"AI slike","cs"=>"Obrázky AI","id"=>"Gambar AI","pl"=>"Obrazy AI","el"=>"Εικόνες AI","nl"=>"AI-afbeeldingen","it"=>"Immagini IA","hu"=>"MI-képek","tr"=>"YZ görselleri","az"=>"Sİ şəkilləri","vi"=>"Ảnh AI","th"=>"ภาพ AI","hi"=>"AI चित्र","ar"=>"صور بالذكاء الاصطناعي","sv"=>"AI-bilder","fi"=>"Tekoälykuvat","da"=>"AI-billeder","nb"=>"KI-bilder","he"=>"תמונות AI","ur"=>"AI تصاویر","ro"=>"Imagini IA","ta"=>"AI படங்கள்","ka"=>"AI სურათები","ja"=>"AI 画像ツール","ko"=>"AI 이미지 도구","fr"=>"Outils IA","de"=>"KI-Bildtools","es"=>"Imagen IA","pt-br"=>"Imagem IA","ru"=>"ИИ-инструменты","zh-hant"=>"AI 圖像工具",_=>tr(lang,"AI image tools")},
"AI 创作台"=>match key{"ja"=>"AI スタジオ","ko"=>"AI 스튜디오","fr"=>"Studio IA","de"=>"KI-Studio","es"=>"Estudio IA","pt-br"=>"Estúdio IA","ru"=>"ИИ-студия","zh-hant"=>"AI 創作台",_=>tr(lang,"AI Studio")},
"AI发牌手"=>match key{"ja"=>"AI カード","ko"=>"AI 카드","fr"=>"Cartes IA","de"=>"KI-Karten","es"=>"Cartas IA","pt-br"=>"Cartas IA","ru"=>"Карты ИИ","zh-hant"=>"AI 發牌手",_=>tr(lang,"AI Dealer")},
"保存导出关闭  F10"=>match key{"uk"=>"Зберегти, експортувати й закрити  F10","sr-latn"=>"Sačuvaj, izvezi i zatvori  F10","bs"=>"Spremi, izvezi i zatvori  F10","cs"=>"Uložit, exportovat a zavřít  F10","id"=>"Simpan, ekspor, tutup  F10","pl"=>"Zapisz, eksportuj i zamknij  F10","el"=>"Αποθήκευση, εξαγωγή και κλείσιμο  F10","nl"=>"Opslaan, exporteren en sluiten  F10","it"=>"Salva, esporta e chiudi  F10","hu"=>"Mentés, exportálás és bezárás  F10","tr"=>"Kaydet, dışa aktar ve kapat  F10","az"=>"Saxla, ixrac et və bağla  F10","vi"=>"Lưu, xuất và đóng  F10","th"=>"บันทึก ส่งออก และปิด  F10","hi"=>"सहेजें, निर्यात करें और बंद करें  F10","ar"=>"حفظ وتصدير وإغلاق  F10","sv"=>"Spara, exportera och stäng  F10","fi"=>"Tallenna, vie ja sulje  F10","da"=>"Gem, eksportér og luk  F10","nb"=>"Lagre, eksporter og lukk  F10","he"=>"שמירה, ייצוא וסגירה  F10","ur"=>"محفوظ، برآمد اور بند کریں  F10","ro"=>"Salvează, exportă și închide  F10","ta"=>"சேமித்து ஏற்றுமதி செய்து மூடு  F10","ka"=>"შენახვა, ექსპორტი და დახურვა  F10","ja"=>"保存・書き出し・閉じる  F10","ko"=>"저장·내보내기·닫기 F10","fr"=>"Enregistrer et fermer F10","de"=>"Speichern und schließen F10","es"=>"Guardar y cerrar F10","pt-br"=>"Salvar e fechar F10","ru"=>"Сохранить и закрыть F10","zh-hant"=>"儲存匯出關閉 F10",_=>tr(lang,"Save Export Close  F10")},
"导出…"=>match key{"uk"=>"Експорт…","sr-latn"=>"Izvezi…","bs"=>"Izvezi…","cs"=>"Exportovat…","id"=>"Ekspor…","pl"=>"Eksportuj…","el"=>"Εξαγωγή…","nl"=>"Exporteren…","it"=>"Esporta…","hu"=>"Exportálás…","tr"=>"Dışa aktar…","az"=>"İxrac et…","vi"=>"Xuất…","th"=>"ส่งออก…","hi"=>"निर्यात…","ar"=>"تصدير…","sv"=>"Exportera…","fi"=>"Vie…","da"=>"Eksportér…","nb"=>"Eksporter…","he"=>"ייצוא…","ur"=>"برآمد کریں…","ro"=>"Exportă…","ta"=>"ஏற்றுமதி…","ka"=>"ექსპორტი…","ja"=>"書き出し…","ko"=>"내보내기…","fr"=>"Exporter…","de"=>"Exportieren…","es"=>"Exportar…","pt-br"=>"Exportar…","ru"=>"Экспорт…","zh-hant"=>"匯出…",_=>tr(lang,"Export…")},
"快速导出  F12"=>match key{"uk"=>"Швидкий експорт  F12","sr-latn"=>"Brzi izvoz  F12","bs"=>"Brzi izvoz  F12","cs"=>"Rychlý export  F12","id"=>"Ekspor cepat  F12","pl"=>"Szybki eksport  F12","el"=>"Γρήγορη εξαγωγή  F12","nl"=>"Snel exporteren  F12","it"=>"Esportazione rapida  F12","hu"=>"Gyors export  F12","tr"=>"Hızlı dışa aktar  F12","az"=>"Sürətli ixrac  F12","vi"=>"Xuất nhanh  F12","th"=>"ส่งออกด่วน  F12","hi"=>"त्वरित निर्यात  F12","ar"=>"تصدير سريع  F12","sv"=>"Snabbexport  F12","fi"=>"Pikavienti  F12","da"=>"Hurtig eksport  F12","nb"=>"Hurtigeksport  F12","he"=>"ייצוא מהיר  F12","ur"=>"فوری برآمد  F12","ro"=>"Export rapid  F12","ta"=>"விரைவு ஏற்றுமதி  F12","ka"=>"სწრაფი ექსპორტი  F12","ja"=>"クイック書き出し  F12","ko"=>"빠른 내보내기 F12","fr"=>"Export rapide F12","de"=>"Schnellexport F12","es"=>"Exportación rápida F12","pt-br"=>"Exportação rápida F12","ru"=>"Быстрый экспорт F12","zh-hant"=>"快速匯出 F12",_=>tr(lang,"Quick Export  F12")},
"水印"=>match key{"uk"=>"Водяний знак","sr-latn"=>"Vodeni žig","bs"=>"Vodeni žig","cs"=>"Vodoznak","id"=>"Tanda air","pl"=>"Znak wodny","el"=>"Υδατογράφημα","nl"=>"Watermerk","it"=>"Filigrana","hu"=>"Vízjel","tr"=>"Filigran","az"=>"Su nişanı","vi"=>"Hình mờ","th"=>"ลายน้ำ","hi"=>"वॉटरमार्क","ar"=>"علامة مائية","sv"=>"Vattenstämpel","fi"=>"Vesileima","da"=>"Vandmærke","nb"=>"Vannmerke","he"=>"סימן מים","ur"=>"واٹر مارک","ro"=>"Filigran","ta"=>"நீர்க்குறி","ka"=>"წყლის ნიშანი","ja"=>"透かし","ko"=>"워터마크","fr"=>"Filigrane","de"=>"Wasserzeichen","es"=>"Marca de agua","pt-br"=>"Marca d’água","ru"=>"Водяной знак","zh-hant"=>"浮水印",_=>tr(lang,"Watermark")},
"模型"=>match key{"uk"=>"Модель","sr-latn"=>"Model","bs"=>"Model","cs"=>"Model","id"=>"Model","pl"=>"Model","el"=>"Μοντέλο","nl"=>"Model","it"=>"Modello","hu"=>"Modell","tr"=>"Model","az"=>"Model","vi"=>"Mô hình","th"=>"โมเดล","hi"=>"मॉडल","ar"=>"النموذج","sv"=>"Modell","fi"=>"Malli","da"=>"Model","nb"=>"Modell","he"=>"מודל","ur"=>"ماڈل","ro"=>"Model","ta"=>"மாதிரி","ka"=>"მოდელი","ja"=>"モデル","ko"=>"모델","fr"=>"Modèle","de"=>"Modell","es"=>"Modelo","pt-br"=>"Modelo","ru"=>"Модель","zh-hant"=>"模型",_=>tr(lang,"Model")},
"配置"=>match key{"uk"=>"Параметри","sr-latn"=>"Postavke","bs"=>"Postavke","cs"=>"Nastavení","id"=>"Setelan","pl"=>"Ustawienia","el"=>"Ρυθμίσεις","nl"=>"Instellingen","it"=>"Impostazioni","hu"=>"Beállítások","tr"=>"Ayarlar","az"=>"Ayarlar","vi"=>"Cài đặt","th"=>"ตั้งค่า","hi"=>"सेटिंग","ar"=>"الإعدادات","sv"=>"Inställningar","fi"=>"Asetukset","da"=>"Indstillinger","nb"=>"Innstillinger","he"=>"הגדרות","ur"=>"ترتیبات","ro"=>"Setări","ta"=>"அமைப்புகள்","ka"=>"პარამეტრები","ja"=>"設定","ko"=>"설정","fr"=>"Réglages","de"=>"Einstellungen","es"=>"Ajustes","pt-br"=>"Ajustes","ru"=>"Настройки","zh-hant"=>"設定",_=>tr(lang,"Settings")},
"任务"=>match key{"uk"=>"Завдання","sr-latn"=>"Zadaci","bs"=>"Zadaci","cs"=>"Úlohy","id"=>"Tugas","pl"=>"Zadania","el"=>"Εργασίες","nl"=>"Taken","it"=>"Attività","hu"=>"Feladatok","tr"=>"Görevler","az"=>"Tapşırıqlar","vi"=>"Tác vụ","th"=>"งาน","hi"=>"कार्य","ar"=>"المهام","sv"=>"Uppgifter","fi"=>"Tehtävät","da"=>"Opgaver","nb"=>"Oppgaver","he"=>"משימות","ur"=>"کام","ro"=>"Sarcini","ta"=>"பணிகள்","ka"=>"ამოცანები","ja"=>"タスク","ko"=>"작업","fr"=>"Tâches","de"=>"Aufgaben","es"=>"Tareas","pt-br"=>"Tarefas","ru"=>"Задачи","zh-hant"=>"任務",_=>tr(lang,"Tasks")},
"更多模型…"=>match key{"ja"=>"他のモデル…","ko"=>"더 많은 모델…","fr"=>"Autres modèles…","de"=>"Weitere Modelle…","es"=>"Más modelos…","pt-br"=>"Mais modelos…","ru"=>"Другие модели…","zh-hant"=>"更多模型…",_=>tr(lang,"More models…")},
"移除"=>match key{"uk"=>"Видалити","sr-latn"=>"Ukloni","bs"=>"Ukloni","cs"=>"Odstranit","id"=>"Hapus","pl"=>"Usuń","el"=>"Αφαίρεση","nl"=>"Verwijderen","it"=>"Rimuovi","hu"=>"Eltávolítás","tr"=>"Kaldır","az"=>"Sil","vi"=>"Xóa","th"=>"ลบ","hi"=>"हटाएँ","ar"=>"إزالة","sv"=>"Ta bort","fi"=>"Poista","da"=>"Fjern","nb"=>"Fjern","he"=>"הסרה","ur"=>"ہٹائیں","ro"=>"Elimină","ta"=>"நீக்கு","ka"=>"წაშლა","ja"=>"削除","ko"=>"제거","fr"=>"Retirer","de"=>"Entfernen","es"=>"Eliminar","pt-br"=>"Remover","ru"=>"Удалить","zh-hant"=>"移除",_=>tr(lang,"Remove")},
"编辑"=>match key{"uk"=>"Змінити","sr-latn"=>"Uredi","bs"=>"Uredi","cs"=>"Upravit","id"=>"Edit","pl"=>"Edytuj","el"=>"Αλλαγή","nl"=>"Bewerken","it"=>"Modifica","hu"=>"Szerkesztés","tr"=>"Düzenle","az"=>"Düzəlt","vi"=>"Sửa","th"=>"แก้ไข","hi"=>"संपादन","ar"=>"تحرير","sv"=>"Redigera","fi"=>"Muokkaa","da"=>"Rediger","nb"=>"Rediger","he"=>"עריכה","ur"=>"ترمیم","ro"=>"Editează","ta"=>"திருத்து","ka"=>"შეცვლა","ja"=>"編集","ko"=>"편집","fr"=>"Modifier","de"=>"Bearbeiten","es"=>"Editar","pt-br"=>"Editar","ru"=>"Правка","zh-hant"=>"編輯",_=>tr(lang,"Edit")},
"创建"=>match key{"uk"=>"Створити","sr-latn"=>"Napravi","bs"=>"Kreiraj","cs"=>"Vytvořit","id"=>"Buat","pl"=>"Utwórz","el"=>"Δημιουργία","nl"=>"Maken","it"=>"Crea","hu"=>"Létrehozás","tr"=>"Oluştur","az"=>"Yarat","vi"=>"Tạo","th"=>"สร้าง","hi"=>"बनाएँ","ar"=>"إنشاء","sv"=>"Skapa","fi"=>"Luo","da"=>"Opret","nb"=>"Opprett","he"=>"יצירה","ur"=>"بنائیں","ro"=>"Creează","ta"=>"உருவாக்கு","ka"=>"შექმნა","ja"=>"作成","ko"=>"만들기","fr"=>"Créer","de"=>"Erstellen","es"=>"Crear","pt-br"=>"Criar","ru"=>"Создать","zh-hant"=>"建立",_=>tr(lang,"Create")},
"扩展"=>match key{"uk"=>"Розширити","sr-latn"=>"Proširi","bs"=>"Proširi","cs"=>"Rozšířit","id"=>"Perluas","pl"=>"Rozszerz","el"=>"Επέκταση","nl"=>"Uitbreiden","it"=>"Estendi","hu"=>"Bővítés","tr"=>"Genişlet","az"=>"Genişləndir","vi"=>"Mở rộng","th"=>"ขยาย","hi"=>"विस्तार","ar"=>"توسيع","sv"=>"Utöka","fi"=>"Laajenna","da"=>"Udvid","nb"=>"Utvid","he"=>"הרחבה","ur"=>"پھیلائیں","ro"=>"Extinde","ta"=>"விரிவாக்கு","ka"=>"გაფართოება","ja"=>"拡張","ko"=>"확장","fr"=>"Étendre","de"=>"Erweitern","es"=>"Ampliar","pt-br"=>"Estender","ru"=>"Расширить","zh-hant"=>"擴展",_=>tr(lang,"Extend")},
"分镜"=>match key{"uk"=>"Розкадрування","sr-latn"=>"Kadrovi","bs"=>"Kadrovi","cs"=>"Scénář","id"=>"Papan cerita","pl"=>"Kadry","el"=>"Καρέ","nl"=>"Storyboard","it"=>"Storyboard","hu"=>"Képsor","tr"=>"Öykü panosu","az"=>"Kadrlar","vi"=>"Phân cảnh","th"=>"สตอรีบอร์ด","hi"=>"स्टोरीबोर्ड","ar"=>"لوحة القصة","sv"=>"Bildmanus","fi"=>"Kuvasarja","da"=>"Storyboard","nb"=>"Dreiebok","he"=>"לוח סיפור","ur"=>"اسٹوری بورڈ","ro"=>"Scenariu","ta"=>"காட்சிப்பலகை","ka"=>"კადრები","ja"=>"絵コンテ","ko"=>"스토리보드","fr"=>"Storyboard","de"=>"Storyboard","es"=>"Guion","pt-br"=>"Storyboard","ru"=>"Раскадровка","zh-hant"=>"分鏡",_=>tr(lang,"Storyboard")},
"参考图"=>match key{"uk"=>"Зразок","sr-latn"=>"Referenca","bs"=>"Referenca","cs"=>"Předloha","id"=>"Referensi","pl"=>"Wzór","el"=>"Αναφορά","nl"=>"Referentie","it"=>"Riferimento","hu"=>"Minta","tr"=>"Referans","az"=>"Nümunə","vi"=>"Ảnh mẫu","th"=>"ภาพอ้างอิง","hi"=>"संदर्भ चित्र","ar"=>"صورة مرجعية","sv"=>"Referens","fi"=>"Mallikuva","da"=>"Reference","nb"=>"Referanse","he"=>"תמונת ייחוס","ur"=>"حوالہ تصویر","ro"=>"Referință","ta"=>"குறிப்புப் படம்","ka"=>"ნიმუში","ja"=>"参照画像","ko"=>"참조 이미지","fr"=>"Références","de"=>"Referenzen","es"=>"Referencias","pt-br"=>"Referências","ru"=>"Образцы","zh-hant"=>"參考圖",_=>tr(lang,"References")},
"添加…"=>match key{"uk"=>"Додати…","sr-latn"=>"Dodaj…","bs"=>"Dodaj…","cs"=>"Přidat…","id"=>"Tambah…","pl"=>"Dodaj…","el"=>"Προσθήκη…","nl"=>"Toevoegen…","it"=>"Aggiungi…","hu"=>"Hozzáadás…","tr"=>"Ekle…","az"=>"Əlavə et…","vi"=>"Thêm…","th"=>"เพิ่ม…","hi"=>"जोड़ें…","ar"=>"إضافة…","sv"=>"Lägg till…","fi"=>"Lisää…","da"=>"Tilføj…","nb"=>"Legg til…","he"=>"הוספה…","ur"=>"شامل کریں…","ro"=>"Adaugă…","ta"=>"சேர்…","ka"=>"დამატება…","ja"=>"追加…","ko"=>"추가…","fr"=>"Ajouter…","de"=>"Hinzufügen…","es"=>"Añadir…","pt-br"=>"Adicionar…","ru"=>"Добавить…","zh-hant"=>"新增…",_=>tr(lang,"Add…")},
"粘贴"=>match key{"uk"=>"Вставити","sr-latn"=>"Nalepi","bs"=>"Zalijepi","cs"=>"Vložit","id"=>"Tempel","pl"=>"Wklej","el"=>"Επικόλληση","nl"=>"Plakken","it"=>"Incolla","hu"=>"Beillesztés","tr"=>"Yapıştır","az"=>"Yapışdır","vi"=>"Dán","th"=>"วาง","hi"=>"चिपकाएँ","ar"=>"لصق","sv"=>"Klistra in","fi"=>"Liitä","da"=>"Indsæt","nb"=>"Lim inn","he"=>"הדבקה","ur"=>"چسپاں کریں","ro"=>"Lipește","ta"=>"ஒட்டு","ka"=>"ჩასმა","ja"=>"ペースト","ko"=>"붙여넣기","fr"=>"Coller","de"=>"Einfügen","es"=>"Pegar","pt-br"=>"Colar","ru"=>"Вставить","zh-hant"=>"貼上",_=>tr(lang,"Paste")},
"当前图层"=>match key{"uk"=>"Поточний шар","sr-latn"=>"Trenutni sloj","bs"=>"Trenutni sloj","cs"=>"Aktuální vrstva","id"=>"Lapisan aktif","pl"=>"Bieżąca warstwa","el"=>"Τρέχον επίπεδο","nl"=>"Huidige laag","it"=>"Livello attivo","hu"=>"Aktív réteg","tr"=>"Etkin katman","az"=>"Cari qat","vi"=>"Lớp hiện tại","th"=>"เลเยอร์ปัจจุบัน","hi"=>"वर्तमान परत","ar"=>"الطبقة الحالية","sv"=>"Aktuellt lager","fi"=>"Nykyinen taso","da"=>"Aktuelt lag","nb"=>"Aktivt lag","he"=>"השכבה הנוכחית","ur"=>"موجودہ تہہ","ro"=>"Strat curent","ta"=>"தற்போதைய அடுக்கு","ka"=>"მიმდინარე ფენა","ja"=>"現在のレイヤー","ko"=>"현재 레이어","fr"=>"Calque actif","de"=>"Aktive Ebene","es"=>"Capa actual","pt-br"=>"Camada atual","ru"=>"Активный слой","zh-hant"=>"目前圖層",_=>tr(lang,"Current Layer")},
"生成数量"=>match key{"uk"=>"Кількість","sr-latn"=>"Broj slika","bs"=>"Broj slika","cs"=>"Počet obrázků","id"=>"Jumlah gambar","pl"=>"Liczba obrazów","el"=>"Πλήθος εικόνων","nl"=>"Aantal beelden","it"=>"Numero di immagini","hu"=>"Képek száma","tr"=>"Görsel sayısı","az"=>"Şəkil sayı","vi"=>"Số ảnh","th"=>"จำนวนภาพ","hi"=>"चित्रों की संख्या","ar"=>"عدد الصور","sv"=>"Antal bilder","fi"=>"Kuvien määrä","da"=>"Antal billeder","nb"=>"Antall bilder","he"=>"מספר תמונות","ur"=>"تصاویر کی تعداد","ro"=>"Număr de imagini","ta"=>"பட எண்ணிக்கை","ka"=>"სურათების რაოდენობა","ja"=>"生成枚数","ko"=>"생성 수","fr"=>"Quantité","de"=>"Bildanzahl","es"=>"Cantidad","pt-br"=>"Quantidade","ru"=>"Количество","zh-hant"=>"生成數量",_=>tr(lang,"Image count")},
"目标"=>match key{"uk"=>"Ціль","sr-latn"=>"Cilj","bs"=>"Cilj","cs"=>"Cíl","id"=>"Tujuan","pl"=>"Cel","el"=>"Στόχος","nl"=>"Doel","it"=>"Destinazione","hu"=>"Cél","tr"=>"Hedef","az"=>"Hədəf","vi"=>"Đích","th"=>"ปลายทาง","hi"=>"लक्ष्य","ar"=>"الوجهة","sv"=>"Mål","fi"=>"Kohde","da"=>"Mål","nb"=>"Mål","he"=>"יעד","ur"=>"منزل","ro"=>"Destinație","ta"=>"இலக்கு","ka"=>"სამიზნე","ja"=>"出力先","ko"=>"대상","fr"=>"Destination","de"=>"Ziel","es"=>"Destino","pt-br"=>"Destino","ru"=>"Назначение","zh-hant"=>"目標",_=>tr(lang,"Destination")},
"新建图层"=>match key{"uk"=>"Новий шар","sr-latn"=>"Novi sloj","bs"=>"Novi sloj","cs"=>"Nová vrstva","id"=>"Lapisan baru","pl"=>"Nowa warstwa","el"=>"Νέο επίπεδο","nl"=>"Nieuwe laag","it"=>"Nuovo livello","hu"=>"Új réteg","tr"=>"Yeni katman","az"=>"Yeni qat","vi"=>"Lớp mới","th"=>"เลเยอร์ใหม่","hi"=>"नई परत","ar"=>"طبقة جديدة","sv"=>"Nytt lager","fi"=>"Uusi taso","da"=>"Nyt lag","nb"=>"Nytt lag","he"=>"שכבה חדשה","ur"=>"نئی تہہ","ro"=>"Strat nou","ta"=>"புதிய அடுக்கு","ka"=>"ახალი ფენა","ja"=>"新規レイヤー","ko"=>"새 레이어","fr"=>"Nouveau calque","de"=>"Neue Ebene","es"=>"Nueva capa","pt-br"=>"Nova camada","ru"=>"Новый слой","zh-hant"=>"新增圖層",_=>tr(lang,"New Layer")},
"候选图库"=>match key{"uk"=>"Галерея","sr-latn"=>"Galerija","bs"=>"Galerija","cs"=>"Galerie","id"=>"Galeri","pl"=>"Galeria","el"=>"Συλλογή","nl"=>"Galerij","it"=>"Galleria","hu"=>"Galéria","tr"=>"Galeri","az"=>"Qalereya","vi"=>"Thư viện","th"=>"แกลเลอรี","hi"=>"गैलरी","ar"=>"المعرض","sv"=>"Galleri","fi"=>"Galleria","da"=>"Galleri","nb"=>"Galleri","he"=>"גלריה","ur"=>"گیلری","ro"=>"Galerie","ta"=>"படத்தொகுப்பு","ka"=>"გალერეა","ja"=>"候補ギャラリー","ko"=>"갤러리","fr"=>"Galerie","de"=>"Galerie","es"=>"Galería","pt-br"=>"Galeria","ru"=>"Галерея","zh-hant"=>"候選圖庫",_=>tr(lang,"Gallery")},
"更新日志"=>match key{"uk"=>"Що нового","sr-latn"=>"Novosti","bs"=>"Novosti","cs"=>"Novinky","id"=>"Yang baru","pl"=>"Nowości","el"=>"Νέα","nl"=>"Wat is er nieuw","it"=>"Novità","hu"=>"Újdonságok","tr"=>"Yenilikler","az"=>"Yeniliklər","vi"=>"Có gì mới","th"=>"มีอะไรใหม่","hi"=>"नया क्या है","ar"=>"ما الجديد","sv"=>"Nyheter","fi"=>"Uutta","da"=>"Nyheder","nb"=>"Nyheter","he"=>"מה חדש","ur"=>"نیا کیا ہے","ro"=>"Noutăți","ta"=>"புதியவை","ka"=>"სიახლეები","ja"=>"新機能","ko"=>"새로운 기능","fr"=>"Nouveautés","de"=>"Neuerungen","es"=>"Novedades","pt-br"=>"Novidades","ru"=>"Что нового","zh-hant"=>"更新日誌",_=>tr(lang,"What's New")},
"API 配置"=>match key{"ja"=>"API 設定","ko"=>"API 설정","fr"=>"Réglages API","de"=>"API-Einstellungen","es"=>"Ajustes API","pt-br"=>"Ajustes API","ru"=>"Настройки API","zh-hant"=>"API 設定",_=>tr(lang,"API settings")},
"提示词"=>match key{"ja"=>"プロンプト","ko"=>"프롬프트","fr"=>"Invite","de"=>"Prompt","es"=>"Instrucción","pt-br"=>"Prompt","ru"=>"Запрос","zh-hant"=>"提示詞",_=>tr(lang,"Prompt")},
"生成"=>match key{"ja"=>"生成","ko"=>"생성","fr"=>"Générer","de"=>"Generieren","es"=>"Generar","pt-br"=>"Gerar","ru"=>"Создать","zh-hant"=>"生成",_=>tr(lang,"Generate")},
"打开图像或创建文档"=>match key{"ja"=>"画像を開くかドキュメントを作成してください","ko"=>"이미지를 열거나 문서를 만드세요","fr"=>"Ouvrez une image ou créez un document","de"=>"Bild öffnen oder Dokument erstellen","es"=>"Abre una imagen o crea un documento","pt-br"=>"Abra uma imagem ou crie um documento","ru"=>"Откройте изображение или создайте документ","zh-hant"=>"開啟圖片或建立文件",_=>tr(lang,"Open an image or create a document")},
"可先输入移除要求，再框选区域。留空则自动补全背景。"=>tr(lang,"Enter removal instructions, then select an area. Leave blank to fill automatically."),
"描述想要的修改。有选区时，留空即移除选区内容并补全背景。"=>match key{"ja"=>"変更内容を入力してください。空欄のままにすると選択範囲を削除し、背景を補完します。",_=>tr(lang,"Describe your edit. Leave blank to remove the selection and fill the background.")},
"描述想生成的画面"=>match key{"ja"=>"生成したい画像を入力してください",_=>tr(lang,"Describe the image to generate")},
"描述向外延伸的背景"=>match key{"ja"=>"拡張する背景を説明してください",_=>tr(lang,"Describe the extended background")},
"生成横向排列的连续四帧分镜"=>match key{"ja"=>"横に並んだ4コマの絵コンテを生成",_=>tr(lang,"Create four frames in a row")},
"刷新"=>match key{"ja"=>"更新",_=>tr(lang,"Refresh")},
"当前选区"=>match key{"ja"=>"現在の選択範囲",_=>tr(lang,"Current Selection")},
"全图"=>match key{"ja"=>"画像全体",_=>tr(lang,"Whole image")},
"移除参考图"=>match key{"ja"=>"参照画像を削除",_=>tr(lang,"Remove reference")},
"参考选区周围像素"=>match key{"ja"=>"選択範囲周辺のピクセルを参照",_=>tr(lang,"Include surrounding pixels")},
"选区扩展"=>match key{"ja"=>"選択範囲を拡張",_=>tr(lang,"Expand Selection")},
"边缘融合"=>match key{"ja"=>"境界のぼかし",_=>tr(lang,"Edge blend")},
"深度融合"=>match key{"ja"=>"深度の合成",_=>tr(lang,"Depth blend")},
"保存配置"=>match key{"ja"=>"設定を保存",_=>tr(lang,"Save settings")},
"关闭"=>match key{"ja"=>"閉じる",_=>tr(lang,"Close")},
"发牌"=>match key{"ja"=>"実行",_=>tr(lang,"Deal")},
"图钉"=>match key{"ja"=>"ピン留め",_=>tr(lang,"Pin")},
"创作台"=>match key{"ja"=>"スタジオ",_=>tr(lang,"Studio")},
"通道抠图"=>match key{"ja"=>"チャンネル切り抜き",_=>tr(lang,"Channel Cutout")},
"一键打码"=>match key{"ja"=>"モザイク",_=>tr(lang,"Redact")},
"识字复制"=>match key{"ja"=>"文字のコピー",_=>tr(lang,"Copy text")},
"原位快改"=>match key{"ja"=>"直接編集",_=>tr(lang,"Edit in place")},
"大爆炸"=>match key{"ja"=>"文字認識",_=>tr(lang,"Text recognition")},

"区域画质压缩"=>match key{"ja"=>"部分圧縮",_=>tr(lang,"Local JPEG quality")},
"审稿水印设置"=>match key{"ja"=>"透かし設定",_=>tr(lang,"Watermark settings")},
"自动宽度"=>match key{"ja"=>"幅自動",_=>tr(lang,"Auto W")},
"自动高度"=>match key{"ja"=>"高さ自動",_=>tr(lang,"Auto H")},
"固定尺寸"=>match key{"ja"=>"固定",_=>tr(lang,"Fixed")},
"深灰"=>match key{"ja"=>"ダークグレー",_=>tr(lang,"Dark gray")},
"中灰"=>match key{"ja"=>"グレー",_=>tr(lang,"Medium gray")},
"浅灰"=>match key{"ja"=>"ライトグレー",_=>tr(lang,"Light gray")},
"亮白"=>match key{"ja"=>"ホワイト",_=>tr(lang,"White")},
"工作室 · 深"=>match key{"ja"=>"スタジオ・暗",_=>tr(lang,"Studio dark")},
"工作室 · 浅"=>match key{"ja"=>"スタジオ・明",_=>tr(lang,"Studio light")},
"柔和 · 深"=>match key{"ja"=>"ソフト・暗",_=>tr(lang,"Soft dark")},
"柔和 · 浅"=>match key{"ja"=>"ソフト・明",_=>tr(lang,"Soft light")},
"月光紫"=>match key{"ja"=>"月光バイオレット",_=>tr(lang,"Moonlight Violet")},
"图像模型"=>match key{"ja"=>"画像モデル",_=>tr(lang,"Image model")},
"模型 ID"=>match key{"ja"=>"モデル ID",_=>tr(lang,"Model ID")},
"默认模型 ID"=>match key{"ja"=>"既定のモデル ID",_=>tr(lang,"Default model ID")},
"API 控制台"=>match key{"ja"=>"API コンソール",_=>tr(lang,"API Console")},
"配置已保存"=>match key{"zh-hant"=>"設定已儲存","ja"=>"設定を保存しました",_=>tr(lang,"Settings saved")},
"未获取到在线模型列表，仍可使用已配置的模型。"=>match key{"zh-hant"=>"未取得線上模型清單，仍可使用已設定的模型。","ja"=>"オンラインのモデル一覧を取得できませんでした。設定済みのモデルは引き続き選択できます。",_=>tr(lang,"Online model list unavailable. You can still select configured models.")},
"仅显示图标"=>match key{"ja"=>"アイコンのみ",_=>tr(lang,"Icons only")},
"粘贴参考图"=>match key{"ja"=>"参照画像をペースト",_=>tr(lang,"Paste reference")},
"一键打码设置…"=>match key{"ja"=>"モザイク設定…",_=>tr(lang,"Redaction settings…")},
"服务与账户"=>match key{"ja"=>"サービスとアカウント",_=>tr(lang,"Services and accounts")},
"接口地址"=>match key{"ja"=>"エンドポイント",_=>tr(lang,"Endpoint")},
"我的项目"=>match key{"ja"=>"マイプロジェクト",_=>tr(lang,"My projects")},
"每个模型生成数量"=>match key{"ja"=>"モデルごとの生成枚数",_=>tr(lang,"Images per model")},
"描述主体、场景、光线与画面比例…"=>match key{"ja"=>"被写体、背景、光、縦横比などを入力…",_=>tr(lang,"Subject, scene, lighting and aspect ratio…")},
"生成的图片会显示在这里"=>match key{"ja"=>"生成された画像がここに表示されます",_=>tr(lang,"Generated images appear here")},
"卡牌主题"=>match key{"ja"=>"カードテーマ",_=>tr(lang,"Card theme")},
"文件夹"=>match key{"ja"=>"フォルダー",_=>tr(lang,"Folder")},
"剪贴板"=>match key{"ja"=>"クリップボード",_=>tr(lang,"Clipboard")},
"打开…"=>match key{"ja"=>"開く…",_=>tr(lang,"Open…")},
"新建…"=>match key{"ja"=>"新規…",_=>tr(lang,"New…")},
"返回画布"=>match key{"ja"=>"キャンバスに戻る",_=>tr(lang,"Back to canvas")},
"快捷键"=>match key{"ja"=>"キーボードショートカット",_=>tr(lang,"Keyboard Shortcuts")},
"面板布局"=>match key{"ja"=>"パネルの配置",_=>tr(lang,"Panel layout")},
"暂存盘"=>match key{"ja"=>"仮想記憶ディスク",_=>tr(lang,"Scratch Disks")},
"最近项目"=>match key{"ja"=>"最近のファイル",_=>tr(lang,"Recent files")},
"打点"=>match key{"ja"=>"記録",_=>tr(lang,"Mark")},
"记账"=>match key{"ja"=>"帳簿",_=>tr(lang,"Ledger")},
"番茄钟"=>match key{"ja"=>"タイマー",_=>tr(lang,"Timer")},
"在线音乐"=>match key{"ja"=>"音楽",_=>tr(lang,"Music")},
_=>text
    }
}

#[test]
fn station_component_menu_translations() {
    for code in ["zh-hans", "zh-hant"] {
        let lang = Lang::from_code(code).unwrap();
        for label in ["Layer Cleanup","Duplicate Group…","Lock Group","Show Group","Hide Group","New Artboard","Artboard from Group","Copy CSS"] {
            assert_ne!(tr(lang,label),label);
        }
    }
}
