use crate::entry::Entry;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IconTheme {
    Ascii,
    Nerd,
    Emoji,
}

impl IconTheme {
    pub fn next(self) -> Self {
        match self {
            IconTheme::Ascii => IconTheme::Nerd,
            IconTheme::Nerd => IconTheme::Emoji,
            IconTheme::Emoji => IconTheme::Ascii,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            IconTheme::Ascii => "ascii",
            IconTheme::Nerd => "nerd",
            IconTheme::Emoji => "emoji",
        }
    }

    pub fn from_label(label: &str) -> Option<IconTheme> {
        [IconTheme::Ascii, IconTheme::Nerd, IconTheme::Emoji]
            .into_iter()
            .find(|t| t.label() == label.trim())
    }
}

/// Where the last icon theme picked with `i` is remembered:
/// $XDG_STATE_HOME/lazyfm/icons, usually ~/.local/state/lazyfm/icons.
/// It's state, not config: lazyfm writes it, you never have to.
fn theme_file() -> Option<std::path::PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/state"))
        })?;
    Some(state.join("lazyfm").join("icons"))
}

/// The theme to start with: $LAZYFM_ICONS if set, then whatever `i` picked
/// last time, then nerd.
pub fn saved_theme() -> IconTheme {
    let from_env = std::env::var("LAZYFM_ICONS")
        .ok()
        .and_then(|v| IconTheme::from_label(&v));
    let from_file = || {
        let text = std::fs::read_to_string(theme_file()?).ok()?;
        IconTheme::from_label(&text)
    };
    from_env.or_else(from_file).unwrap_or(IconTheme::Nerd)
}

pub fn save_theme(theme: IconTheme) -> std::io::Result<()> {
    let file = theme_file().ok_or_else(|| std::io::Error::other("no $HOME"))?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(file, theme.label())
}

/// What kind of thing an entry is. Every icon table (ascii, nerd, emoji,
/// sprites, labels) matches on this without a catch-all arm, so adding a
/// kind and forgetting a table is a compile error instead of a silent
/// "file" icon.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Dir,
    Symlink,
    C,
    H,
    Cpp,
    CSharp,
    Rust,
    Python,
    Shell,
    Js,
    Ts,
    React,
    Html,
    Css,
    Java,
    Kotlin,
    Scala,
    Ruby,
    Php,
    Lua,
    Swift,
    Zig,
    Asm,
    Object,
    Library,
    Depfile,
    Dll,
    Binary,
    Wasm,
    Go,
    Json,
    Config,
    Xml,
    Markdown,
    Text,
    Make,
    Lock,
    Git,
    Docker,
    Cargo,
    License,
    Image,
    Audio,
    Video,
    Archive,
    Package,
    Sql,
    Database,
    Spreadsheet,
    Document,
    Presentation,
    Ebook,
    Font,
    Torrent,
    Subtitle,
    Model,
    Certificate,
    Pdf,
    Iso,
    Exec,
    File,
}

impl Kind {
    #[cfg(test)]
    pub const ALL: [Kind; 61] = [
        Kind::Dir,
        Kind::Symlink,
        Kind::C,
        Kind::H,
        Kind::Cpp,
        Kind::CSharp,
        Kind::Rust,
        Kind::Python,
        Kind::Shell,
        Kind::Js,
        Kind::Ts,
        Kind::React,
        Kind::Html,
        Kind::Css,
        Kind::Java,
        Kind::Kotlin,
        Kind::Scala,
        Kind::Ruby,
        Kind::Php,
        Kind::Lua,
        Kind::Swift,
        Kind::Zig,
        Kind::Asm,
        Kind::Object,
        Kind::Library,
        Kind::Depfile,
        Kind::Dll,
        Kind::Binary,
        Kind::Wasm,
        Kind::Go,
        Kind::Json,
        Kind::Config,
        Kind::Xml,
        Kind::Markdown,
        Kind::Text,
        Kind::Make,
        Kind::Lock,
        Kind::Git,
        Kind::Docker,
        Kind::Cargo,
        Kind::License,
        Kind::Image,
        Kind::Audio,
        Kind::Video,
        Kind::Archive,
        Kind::Package,
        Kind::Sql,
        Kind::Database,
        Kind::Spreadsheet,
        Kind::Document,
        Kind::Presentation,
        Kind::Ebook,
        Kind::Font,
        Kind::Torrent,
        Kind::Subtitle,
        Kind::Model,
        Kind::Certificate,
        Kind::Pdf,
        Kind::Iso,
        Kind::Exec,
        Kind::File,
    ];
}

pub fn kind(entry: &Entry) -> Kind {
    let ext = entry.extension().unwrap_or_default();
    let named = entry.name.to_ascii_lowercase();
    if entry.is_symlink {
        Kind::Symlink
    } else if entry.is_dir {
        Kind::Dir
    } else if named == "makefile"
        || named.starts_with("makefile.")
        || named == "gnumakefile"
        || named == "cmakelists.txt"
        || named == "justfile"
    {
        Kind::Make
    } else if named == "dockerfile"
        || named == "containerfile"
        || named.starts_with("docker-compose.")
    {
        Kind::Docker
    } else if named == "cargo.toml" {
        Kind::Cargo
    } else if named == ".gitignore"
        || named == ".gitattributes"
        || named == ".gitmodules"
        || named == ".gitconfig"
    {
        Kind::Git
    } else if named == "license" || named.starts_with("license.") || named.starts_with("copying") {
        Kind::License
    } else if named == "readme" || named == "readme.txt" {
        Kind::Markdown
    } else if named == ".env" || named.starts_with(".env.") {
        Kind::Config
    } else if named.ends_with(".pkg.tar.zst") {
        Kind::Package
    } else if is_versioned_so(&named) {
        Kind::Library
    } else if ext == "obj" && entry.looks_binary {
        // wavefront models are text; a binary .obj is a windows/COFF object file.
        Kind::Object
    } else if ext.is_empty() && entry.is_exec {
        Kind::Exec
    } else {
        classify(&ext)
    }
}

/// "libc.so.6", "libssl.so.3.0.2": shared libraries whose extension is a version.
fn is_versioned_so(name: &str) -> bool {
    name.split_once(".so.").is_some_and(|(_, version)| {
        !version.is_empty() && version.chars().all(|c| c.is_ascii_digit() || c == '.')
    })
}

pub fn glyph(theme: IconTheme, entry: &Entry) -> String {
    let k = kind(entry);
    match theme {
        IconTheme::Ascii => ascii(k),
        IconTheme::Nerd => nerd(k),
        IconTheme::Emoji => emoji(k),
    }
    .to_string()
}

fn classify(ext: &str) -> Kind {
    match ext {
        "c" => Kind::C,
        "h" => Kind::H,
        "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => Kind::Cpp,
        "cs" | "csx" => Kind::CSharp,
        "rs" => Kind::Rust,
        "py" => Kind::Python,
        "sh" | "bash" | "zsh" | "fish" => Kind::Shell,
        "js" | "mjs" | "cjs" => Kind::Js,
        "ts" => Kind::Ts,
        "jsx" | "tsx" => Kind::React,
        "html" | "htm" | "xhtml" => Kind::Html,
        "css" | "scss" | "sass" | "less" => Kind::Css,
        "java" => Kind::Java,
        "kt" | "kts" => Kind::Kotlin,
        "scala" => Kind::Scala,
        "rb" | "gemspec" => Kind::Ruby,
        "php" => Kind::Php,
        "lua" => Kind::Lua,
        "swift" => Kind::Swift,
        "zig" => Kind::Zig,
        "s" | "asm" | "nasm" => Kind::Asm,
        "o" | "ko" | "lo" => Kind::Object,
        "a" | "so" | "dylib" | "lib" | "rlib" | "rmeta" => Kind::Library,
        "dll" => Kind::Dll,
        // make-style dependency lists from gcc -MD and cargo's target/ dir.
        "d" => Kind::Depfile,
        "bin" | "elf" | "hex" | "uf2" | "rom" => Kind::Binary,
        "wasm" => Kind::Wasm,
        "go" => Kind::Go,
        "json" => Kind::Json,
        "toml" | "ini" | "conf" | "cfg" | "yaml" | "yml" | "properties" | "env" => Kind::Config,
        "xml" | "xsd" | "xsl" => Kind::Xml,
        "md" | "markdown" => Kind::Markdown,
        "txt" | "log" => Kind::Text,
        "lock" => Kind::Lock,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" => Kind::Image,
        "mp3" | "flac" | "wav" | "ogg" | "m4a" => Kind::Audio,
        "mp4" | "mkv" | "webm" | "mov" | "avi" => Kind::Video,
        "zip" | "tar" | "gz" | "xz" | "bz2" | "7z" | "rar" | "zst" => Kind::Archive,
        "deb" | "rpm" | "apk" | "appimage" => Kind::Package,
        "sql" => Kind::Sql,
        "db" | "sqlite" | "sqlite3" => Kind::Database,
        "csv" | "tsv" | "xls" | "xlsx" | "ods" => Kind::Spreadsheet,
        "doc" | "docx" | "odt" | "rtf" => Kind::Document,
        "ppt" | "pptx" | "odp" => Kind::Presentation,
        "epub" | "mobi" | "azw" | "azw3" => Kind::Ebook,
        "ttf" | "otf" | "woff" | "woff2" => Kind::Font,
        "torrent" => Kind::Torrent,
        "srt" | "ass" | "ssa" | "vtt" | "sub" => Kind::Subtitle,
        "stl" | "obj" | "fbx" | "blend" | "gltf" | "glb" | "step" | "stp" => Kind::Model,
        "pem" | "crt" | "cer" | "p12" | "pfx" => Kind::Certificate,
        "pdf" => Kind::Pdf,
        "iso" | "img" => Kind::Iso,
        _ => Kind::File,
    }
}

fn ascii(k: Kind) -> &'static str {
    match k {
        Kind::Dir => "[<>]",
        Kind::Symlink => "[->]",
        Kind::C | Kind::H => "[C]",
        Kind::Cpp => "[C+]",
        Kind::CSharp => "[C#]",
        Kind::Rust => "[RS]",
        Kind::Python => "[PY]",
        Kind::Shell => "[SH]",
        Kind::Js => "[JS]",
        Kind::Ts => "[TS]",
        Kind::React => "[JSX]",
        Kind::Html => "[HTML]",
        Kind::Css => "[CSS]",
        Kind::Java => "[JAVA]",
        Kind::Kotlin => "[KT]",
        Kind::Scala => "[SC]",
        Kind::Ruby => "[RB]",
        Kind::Php => "[PHP]",
        Kind::Lua => "[LUA]",
        Kind::Swift => "[SW]",
        Kind::Zig => "[ZIG]",
        Kind::Asm => "[ASM]",
        Kind::Object => "[OBJ]",
        Kind::Library => "[LIB]",
        Kind::Dll => "[DLL]",
        Kind::Depfile => "[DEP]",
        Kind::Binary => "[BIN]",
        Kind::Wasm => "[WASM]",
        Kind::Go => "[GO]",
        Kind::Json => "{ }",
        Kind::Config => "[CFG]",
        Kind::Xml => "[XML]",
        Kind::Markdown => "[MD]",
        Kind::Text => "[TX]",
        Kind::Make => "[MK]",
        Kind::Lock => "[LK]",
        Kind::Git => "[GIT]",
        Kind::Docker => "[DOCK]",
        Kind::Cargo => "[CARGO]",
        Kind::License => "[LIC]",
        Kind::Image => "[IM]",
        Kind::Audio => "[AU]",
        Kind::Video => "[VD]",
        Kind::Archive => "[AR]",
        Kind::Package => "[PKG]",
        Kind::Sql => "[SQL]",
        Kind::Database => "[DB]",
        Kind::Spreadsheet => "[XLS]",
        Kind::Document => "[DOC]",
        Kind::Presentation => "[PPT]",
        Kind::Ebook => "[BOOK]",
        Kind::Font => "[FONT]",
        Kind::Torrent => "[TOR]",
        Kind::Subtitle => "[SUB]",
        Kind::Model => "[3D]",
        Kind::Certificate => "[CERT]",
        Kind::Pdf => "[PDF]",
        Kind::Iso => "[ISO]",
        Kind::Exec => "[X]",
        Kind::File => "[ ]",
    }
}

fn nerd(k: Kind) -> &'static str {
    match k {
        Kind::Dir => "\u{f07b}",
        Kind::Symlink => "\u{f0c1}",
        Kind::C | Kind::H => "\u{e61e}",
        Kind::Cpp => "\u{e61d}",
        Kind::CSharp => "\u{e648}",
        Kind::Rust => "\u{e7a8}",
        Kind::Python => "\u{e73c}",
        Kind::Shell => "\u{f489}",
        Kind::Js => "\u{e74e}",
        Kind::Ts => "\u{e628}",
        Kind::React => "\u{e7ba}",
        Kind::Html => "\u{e736}",
        Kind::Css => "\u{e749}",
        Kind::Java => "\u{e738}",
        Kind::Kotlin => "\u{e634}",
        Kind::Scala => "\u{e737}",
        Kind::Ruby => "\u{e739}",
        Kind::Php => "\u{e73d}",
        Kind::Lua => "\u{e620}",
        Kind::Swift => "\u{e755}",
        Kind::Zig => "\u{e6a9}",
        Kind::Asm => "\u{f471}",
        Kind::Object => "\u{f1b3}",              // fa-cubes
        Kind::Library => "\u{f12e}",             // fa-puzzle-piece
        Kind::Depfile | Kind::Dll => "\u{f0e8}", // fa-sitemap
        Kind::Binary => "\u{f2db}",              // fa-microchip
        Kind::Wasm => "\u{e6a1}",
        Kind::Go => "\u{e626}",
        Kind::Json => "\u{e60b}",
        Kind::Config => "\u{e615}",
        Kind::Xml => "\u{f1c9}",
        Kind::Markdown => "\u{e73e}",
        Kind::Text => "\u{f15c}",
        Kind::Make => "\u{e673}",
        Kind::Lock => "\u{f023}",
        Kind::Git => "\u{e702}",
        Kind::Docker => "\u{e7b0}",
        Kind::Cargo => "\u{e7a8}",
        Kind::License => "\u{f0a3}",
        Kind::Image => "\u{f1c5}",
        Kind::Audio => "\u{f001}",
        Kind::Video => "\u{f03d}",
        Kind::Archive => "\u{f410}",
        Kind::Package => "\u{f187}",
        Kind::Sql => "\u{e706}",
        Kind::Database => "\u{f1c0}",
        Kind::Spreadsheet => "\u{f0ce}",
        Kind::Document => "\u{f15c}",
        Kind::Presentation => "\u{f1c4}",
        Kind::Ebook => "\u{f02d}",
        Kind::Font => "\u{f031}",
        Kind::Torrent => "\u{f0ed}",
        Kind::Subtitle => "\u{f1c8}",
        Kind::Model => "\u{f1b2}",
        Kind::Certificate => "\u{f0a3}",
        Kind::Pdf => "\u{f1c1}",
        Kind::Iso => "\u{f0a0}",
        Kind::Exec => "\u{f489}",
        Kind::File => "\u{f15b}",
    }
}

fn emoji(k: Kind) -> &'static str {
    match k {
        Kind::Dir => "📁",
        Kind::Symlink => "🔗",
        Kind::C | Kind::H => "🅲",
        Kind::Cpp => "🅲",
        Kind::CSharp => "♯",
        Kind::Rust => "🦀",
        Kind::Python => "🐍",
        Kind::Shell => "🐚",
        Kind::Js => "🟨",
        Kind::Ts => "🔷",
        Kind::React => "⚛️",
        Kind::Html => "🌐",
        Kind::Css => "🎨",
        Kind::Java => "☕",
        Kind::Kotlin => "🟪",
        Kind::Scala => "🔴",
        Kind::Ruby => "💎",
        Kind::Php => "🐘",
        Kind::Lua => "🌙",
        Kind::Swift => "🐦",
        Kind::Zig => "⚡",
        Kind::Asm => "🔩",
        Kind::Object => "🧱",
        Kind::Library => "🔌",
        Kind::Depfile | Kind::Dll => "🌳",
        Kind::Binary => "💾",
        Kind::Wasm => "🕸️",
        Kind::Go => "🐹",
        Kind::Json => "🧩",
        Kind::Config => "⚙️",
        Kind::Xml => "🧾",
        Kind::Markdown => "📝",
        Kind::Text => "📄",
        Kind::Make => "🔨",
        Kind::Lock => "🔒",
        Kind::Git => "🌿",
        Kind::Docker => "🐳",
        Kind::Cargo => "🦀",
        Kind::License => "📜",
        Kind::Image => "🖼️",
        Kind::Audio => "🎵",
        Kind::Video => "🎬",
        Kind::Archive => "📦",
        Kind::Package => "📦",
        Kind::Sql => "🗃️",
        Kind::Database => "🗄️",
        Kind::Spreadsheet => "📊",
        Kind::Document => "📃",
        Kind::Presentation => "📽️",
        Kind::Ebook => "📚",
        Kind::Font => "🔤",
        Kind::Torrent => "⬇️",
        Kind::Subtitle => "💬",
        Kind::Model => "🧊",
        Kind::Certificate => "📜",
        Kind::Pdf => "📕",
        Kind::Iso => "💿",
        Kind::Exec => "⚡",
        Kind::File => "📄",
    }
}

pub fn label(entry: &Entry) -> &'static str {
    match kind(entry) {
        Kind::Dir => "directory",
        Kind::Symlink => "symbolic link",
        Kind::C => "c source",
        Kind::H => "c header",
        Kind::Cpp => "c++",
        Kind::CSharp => "c#",
        Kind::Rust => "rust",
        Kind::Python => "python",
        Kind::Shell => "shell",
        Kind::Js => "javascript",
        Kind::Ts => "typescript",
        Kind::React => "react/jsx",
        Kind::Html => "html",
        Kind::Css => "css",
        Kind::Java => "java",
        Kind::Kotlin => "kotlin",
        Kind::Scala => "scala",
        Kind::Ruby => "ruby",
        Kind::Php => "php",
        Kind::Lua => "lua",
        Kind::Swift => "swift",
        Kind::Zig => "zig",
        Kind::Asm => "assembly",
        Kind::Object => "object file",
        Kind::Library => "library",
        Kind::Dll => "dll",
        Kind::Depfile => "dependency file",
        Kind::Binary => "binary",
        Kind::Wasm => "webassembly",
        Kind::Go => "go",
        Kind::Json => "json",
        Kind::Config => "config",
        Kind::Xml => "xml",
        Kind::Markdown => "markdown",
        Kind::Text => "text",
        Kind::Make => "makefile",
        Kind::Lock => "lockfile",
        Kind::Git => "git config",
        Kind::Docker => "docker",
        Kind::Cargo => "cargo manifest",
        Kind::License => "license",
        Kind::Image => "image",
        Kind::Audio => "audio",
        Kind::Video => "video",
        Kind::Archive => "archive",
        Kind::Package => "package",
        Kind::Sql => "sql",
        Kind::Database => "database",
        Kind::Spreadsheet => "spreadsheet",
        Kind::Document => "document",
        Kind::Presentation => "presentation",
        Kind::Ebook => "ebook",
        Kind::Font => "font",
        Kind::Torrent => "torrent",
        Kind::Subtitle => "subtitle",
        Kind::Model => "3d model",
        Kind::Certificate => "certificate",
        Kind::Pdf => "pdf",
        Kind::Iso => "disk image",
        Kind::Exec => "executable",
        Kind::File => "file",
    }
}

pub const SPRITE_W: usize = 16;
pub const SPRITE_H: usize = 16;

/// 16x16 pixel art, one char per pixel. '.' is transparent, every other char
/// is a key into PALETTE. ui draws two pixel rows per terminal row with
/// half blocks, so each pixel comes out roughly square.
pub type Sprite = [&'static str; SPRITE_H];

/// pixel char -> rgb. colors are from the endesga-32 palette plus violet and
/// lavender for the languages that insisted.
pub const PALETTE: [(char, [u8; 3]); 27] = [
    ('k', [0x18, 0x14, 0x25]), // black
    ('S', [0x26, 0x2b, 0x44]), // night
    ('s', [0x3a, 0x44, 0x66]), // slate
    ('G', [0x5a, 0x69, 0x88]), // steel
    ('g', [0x8b, 0x9b, 0xb4]), // gray
    ('W', [0xc0, 0xcb, 0xdc]), // silver
    ('w', [0xff, 0xff, 0xff]), // white
    ('R', [0xa2, 0x26, 0x33]), // maroon
    ('r', [0xe4, 0x3b, 0x44]), // red
    ('m', [0xf6, 0x75, 0x7a]), // pink
    ('O', [0xbe, 0x4a, 0x2f]), // rust
    ('o', [0xf7, 0x76, 0x22]), // orange
    ('a', [0xfe, 0xae, 0x34]), // amber
    ('y', [0xfe, 0xe7, 0x61]), // yellow
    ('e', [0xea, 0xd4, 0xaa]), // beige
    ('t', [0xe4, 0xa6, 0x72]), // tan
    ('T', [0xb8, 0x6f, 0x50]), // brown
    ('D', [0x73, 0x3e, 0x39]), // umber
    ('N', [0x3e, 0x89, 0x48]), // forest
    ('n', [0x63, 0xc7, 0x4d]), // green
    ('B', [0x12, 0x4e, 0x89]), // navy
    ('b', [0x00, 0x99, 0xdb]), // blue
    ('c', [0x2c, 0xe8, 0xf5]), // cyan
    ('P', [0x68, 0x38, 0x6c]), // plum
    ('p', [0xb5, 0x50, 0x88]), // magenta
    ('v', [0x7a, 0x5c, 0xf0]), // violet
    ('l', [0x88, 0x92, 0xbf]), // lavender
];

pub fn pixel_rgb(c: char) -> Option<[u8; 3]> {
    PALETTE.iter().find(|(k, _)| *k == c).map(|(_, rgb)| *rgb)
}

pub fn art(entry: &Entry) -> &'static Sprite {
    sprite(kind(entry))
}

fn sprite(k: Kind) -> &'static Sprite {
    match k {
        Kind::Dir => &DIR,
        Kind::Symlink => &LINK,
        Kind::C => &C,
        Kind::H => &H,
        Kind::Cpp => &CPP,
        Kind::CSharp => &CSHARP,
        Kind::Rust => &RUST,
        Kind::Python => &PYTHON,
        Kind::Shell => &SHELL,
        Kind::Js => &JS,
        Kind::Ts => &TS,
        Kind::React => &REACT,
        Kind::Html => &HTML,
        Kind::Css => &CSS,
        Kind::Java => &JAVA,
        Kind::Kotlin => &KOTLIN,
        Kind::Scala => &SCALA,
        Kind::Ruby => &RUBY,
        Kind::Php => &PHP,
        Kind::Lua => &LUA,
        Kind::Swift => &SWIFT,
        Kind::Zig => &ZIG,
        Kind::Asm => &ASM,
        Kind::Object => &OBJECT,
        Kind::Library => &LIBRARY,
        Kind::Depfile | Kind::Dll => &DEPFILE,
        Kind::Binary => &BINARY,
        Kind::Wasm => &WASM,
        Kind::Go => &GO,
        Kind::Json => &JSON,
        Kind::Config => &CONFIG,
        Kind::Xml => &XML,
        Kind::Markdown => &MARKDOWN,
        Kind::Text => &TEXT,
        Kind::Make => &MAKE,
        Kind::Lock => &LOCK,
        Kind::Git => &GIT,
        Kind::Docker => &DOCKER,
        Kind::Cargo => &CARGO,
        Kind::License => &LICENSE,
        Kind::Image => &IMAGE,
        Kind::Audio => &AUDIO,
        Kind::Video => &VIDEO,
        Kind::Archive => &ARCHIVE,
        Kind::Package => &PACKAGE,
        Kind::Sql => &SQL,
        Kind::Database => &DATABASE,
        Kind::Spreadsheet => &SPREADSHEET,
        Kind::Document => &DOCUMENT,
        Kind::Presentation => &PRESENTATION,
        Kind::Ebook => &EBOOK,
        Kind::Font => &FONT,
        Kind::Torrent => &TORRENT,
        Kind::Subtitle => &SUBTITLE,
        Kind::Model => &MODEL,
        Kind::Certificate => &CERTIFICATE,
        Kind::Pdf => &PDF,
        Kind::Iso => &ISO,
        Kind::Exec => &EXEC,
        Kind::File => &FILE,
    }
}

const FILE: Sprite = [
    "..GGGGGGGG......",
    "..GwwwwwwGG.....",
    "..GwwwwwwGWG....",
    "..GwwwwwwGWWG...",
    "..GwwwwwwGGGGG..",
    "..GwwwwwwwwwwG..",
    "..GwwwwwwwwwwG..",
    "..GwwwwwwwwwwG..",
    "..GwwwwwwwwwwG..",
    "..GwwwwwwwwwwG..",
    "..GwwwwwwwwwwG..",
    "..GwwwwwwwwwwG..",
    "..GwwwwwwwwwwG..",
    "..GwwwwwwwwwwG..",
    "..GWWWWWWWWWWG..",
    "..GGGGGGGGGGGG..",
];

const TEXT: Sprite = [
    "..GGGGGGGG......",
    "..GwwwwwwGG.....",
    "..GwggggwGWG....",
    "..GwwwwwwGWWG...",
    "..GwwwwwwGGGGG..",
    "..GwwwwwwwwwwG..",
    "..GwggggggggwG..",
    "..GwwwwwwwwwwG..",
    "..GwggggggwwwG..",
    "..GwwwwwwwwwwG..",
    "..GwggggggggwG..",
    "..GwwwwwwwwwwG..",
    "..GwgggggwwwwG..",
    "..GwwwwwwwwwwG..",
    "..GWWWWWWWWWWG..",
    "..GGGGGGGGGGGG..",
];

const DOCUMENT: Sprite = [
    "..BBBBBBBB......",
    "..BbbbbbbBB.....",
    "..BbwwwwbBcB....",
    "..BbbbbbbBccB...",
    "..BbbbbbbBBBBB..",
    "..BbbbbbbbbbbB..",
    "..BbwwwwwwwwbB..",
    "..BbbbbbbbbbbB..",
    "..BbwwwwwwwwbB..",
    "..BbbbbbbbbbbB..",
    "..BbwwwwwwbbbB..",
    "..BbbbbbbbbbbB..",
    "..BbwwwwwwwbbB..",
    "..BbbbbbbbbbbB..",
    "..BBBBBBBBBBBB..",
    "..BBBBBBBBBBBB..",
];

const SPREADSHEET: Sprite = [
    "..NNNNNNNN......",
    "..NnnnnnnNN.....",
    "..NnnnnnnNWN....",
    "..NnnnnnnNWWN...",
    "..NnnnnnnNNNNN..",
    "..NnnnnnnnnnnN..",
    "..NnNNNNNNNNnN..",
    "..NnNyyNwwwNnN..",
    "..NnNyyNwwwNnN..",
    "..NnNNNNNNNNnN..",
    "..NnNwwNwwwNnN..",
    "..NnNwwNwwwNnN..",
    "..NnNNNNNNNNnN..",
    "..NnnnnnnnnnnN..",
    "..NNNNNNNNNNNN..",
    "..NNNNNNNNNNNN..",
];

const PDF: Sprite = [
    "..GGGGGGGG......",
    "..GwwwwwwGG.....",
    "..GwggggwGWG....",
    "..GwwwwwwGWWG...",
    "..GwwwwwwGGGGG..",
    "..GwggggggggwG..",
    "..GwwwwwwwwwwG..",
    "..GwwwwwwwwwwG..",
    "rrrrrrrrrrrrrG..",
    "rwwrrwwrrwwwrG..",
    "rwrwrwrwrwrrrG..",
    "rwwrrwrwrwwrrG..",
    "rwrrrwrwrwrrrG..",
    "rwrrrwwrrwrrrG..",
    "RRRRRRRRRRRRRG..",
    "..GGGGGGGGGGGG..",
];

const SQL: Sprite = [
    "..GGGGGGGG......",
    "..GwwwwwwGG.....",
    "..GwggggwGWG....",
    "..GwwwwwwGWWG...",
    "..GwwwwwwGGGGG..",
    "..GwggggggggwG..",
    "..GwwwwwwwwwwG..",
    "..GwwwwwwwwwwG..",
    "bbbbbbbbbbbbbG..",
    "bbwwbbwbbwbbbG..",
    "bwbbbwbwbwbbbG..",
    "bbwbbwbwbwbbbG..",
    "bbbwbwbwbwbbbG..",
    "bwwbbbwwbwwwbG..",
    "BBBBBBBBBBBBBG..",
    "..GGGGGGGGGGGG..",
];

const XML: Sprite = [
    "..GGGGGGGG......",
    "..GwwwwwwGG.....",
    "..GwggggwGWG....",
    "..GwwwwwwGWWG...",
    "..GwwwwwwGGGGG..",
    "..GwggggggggwG..",
    "..GwwwwwwwwwwG..",
    "..GwwwwwwwwwwG..",
    "oooooooooooooG..",
    "ooowooowowoooG..",
    "oowoooowoowooG..",
    "owoooowoooowoG..",
    "oowoowoooowooG..",
    "ooowowooowoooG..",
    "OOOOOOOOOOOOOG..",
    "..GGGGGGGGGGGG..",
];

const ARCHIVE: Sprite = [
    "..GGGGGGgG......",
    "..GwwwwgGGG.....",
    "..GwwwwGgGWG....",
    "..GwwwwgGGWWG...",
    "..GwwwwGgGGGGG..",
    "..GwwwwgGwwwwG..",
    "..GwwwwGgwwwwG..",
    "..GwwwwgGwwwwG..",
    "..GwwwwGgwwwwG..",
    "..GwwwwgGwwwwG..",
    "..GwwwGGGGwwwG..",
    "..GwwwGwwGwwwG..",
    "..GwwwGwwGwwwG..",
    "..GwwwGGGGwwwG..",
    "..GWWWWWWWWWWG..",
    "..GGGGGGGGGGGG..",
];

const DIR: Sprite = [
    "................",
    "................",
    ".TTTTTT.........",
    "TaaaaaaT........",
    "TaaaaaaaTTTTTTT.",
    "TaaaaaaaaaaaaaaT",
    "TaaaaaaaaaaaaaaT",
    "TTTTTTTTTTTTTTTT",
    "TyyyyyyyyyyyyyyT",
    "TyyyyyyyyyyyyyyT",
    "TyyyyyyyyyyyyyyT",
    "TyyyyyyyyyyyyyyT",
    "TyyyyyyyyyyyyyyT",
    "TaaaaaaaaaaaaaaT",
    ".TTTTTTTTTTTTTT.",
    "................",
];

const LINK: Sprite = [
    "................",
    "................",
    "..........c.....",
    "..........cc....",
    "..........ccc...",
    ".....ccccccccc..",
    "...cccccccccccc.",
    "..cbbbbbbbbbbb..",
    "..cbb.....bbb...",
    "..cbb.....bb....",
    "..cbb.....b.....",
    "..cbb...........",
    "..cbb...........",
    "..cbb...........",
    "..cbb...........",
    "................",
];

const C: Sprite = [
    ".......bb.......",
    ".....bbbbbb.....",
    "...bbbbbbbbbb...",
    ".bbbbbbbbbbbbbb.",
    "bbbbbbwwwwwwbbbb",
    "bbbbbwwwwwwwbbbb",
    "bbbbwwwbbbbbbbbb",
    "bbbbwwbbbbbbbbbb",
    "bbbbwwbbBBBBBBBB",
    "bbbbwwwbBBBBBBBB",
    "bbbbbwwwwwwwBBBB",
    "bbbbbbwwwwwwBBBB",
    ".bbbbbbbBBBBBBB.",
    "...bbbbbBBBBB...",
    ".....bbbBBB.....",
    ".......bB.......",
];

const H: Sprite = [
    ".......bb.......",
    ".....bbbbbb.....",
    "...bbbbbbbbbb...",
    ".bbbbbbbbbbbbbb.",
    "bbbbbwwbbwwbbbbb",
    "bbbbbwwbbwwbbbbb",
    "bbbbbwwbbwwbbbbb",
    "bbbbbwwwwwwbbbbb",
    "bbbbbwwwwwwBBBBB",
    "bbbbbwwbBwwBBBBB",
    "bbbbbwwbBwwBBBBB",
    "bbbbbwwbBwwBBBBB",
    ".bbbbbbbBBBBBBB.",
    "...bbbbbBBBBB...",
    ".....bbbBBB.....",
    ".......bB.......",
];

const CPP: Sprite = [
    ".......bb.......",
    ".....bbbbbb.....",
    "...bbbbbbbbbb...",
    ".bbbbbbbbbbbbbb.",
    "bbbbbbbbbbbbbbbb",
    "bbwwwwwbbbbbbbbb",
    "bwwbbbbbbbbbbbbb",
    "bwwbbbbbbwbbbwbb",
    "bwwbbbbbwwwBwwwB",
    "bwwbbbbbBwBBBwBB",
    "bwwbbbbbBBBBBBBB",
    "bbwwwwwbBBBBBBBB",
    ".bbbbbbbBBBBBBB.",
    "...bbbbbBBBBB...",
    ".....bbbBBB.....",
    ".......bB.......",
];

const CSHARP: Sprite = [
    ".......pp.......",
    ".....pppppp.....",
    "...pppppppppp...",
    ".pppppppppppppp.",
    "pppppppppppppppp",
    "pppwwwwwpppppppp",
    "ppwwppppppwpwppp",
    "ppwwpppppwwwwwpp",
    "ppwwppppPPwPwPPP",
    "ppwwppppPwwwwwPP",
    "ppwwppppPPwPwPPP",
    "pppwwwwwPPPPPPPP",
    ".pppppppPPPPPPP.",
    "...pppppPPPPP...",
    ".....pppPPP.....",
    ".......pP.......",
];

const RUST: Sprite = [
    "................",
    "................",
    ".o.o........o.o.",
    ".ooo........ooo.",
    "..o..........o..",
    "..o..oooooo..o..",
    "..o.oooooooo.o..",
    "..oookwookwooo..",
    "..oookkookkooo..",
    ".oooooooooooooo.",
    ".ooooooOOoooooo.",
    "..oooooooooooo..",
    "..O.O.O..O.O.O..",
    ".O.O.O....O.O.O.",
    "................",
    "................",
];

const PYTHON: Sprite = [
    "................",
    ".....bbbbb......",
    "....bwbbbbb.....",
    "....bbbbbbb.....",
    "....bbbbbbb.....",
    ".bbbbbbbbbb.yyy.",
    "bbbbbbbbbbb.yyyy",
    "bbbb........yyyy",
    "bbbb........yyyy",
    "bbbb.yyyyyyyyyyy",
    ".bbb.yyyyyyyyyy.",
    ".....yyyyyyy....",
    ".....yyyyyyy....",
    ".....yyyyywy....",
    "......yyyyy.....",
    "................",
];

const SHELL: Sprite = [
    "................",
    "................",
    ".gggggggggggggg.",
    ".grgagngggggggg.",
    ".gkkkkkkkkkkkkg.",
    ".gknkkkkkkkkkkg.",
    ".gkknkkkkkkkkkg.",
    ".gkkknkkkkkkkkg.",
    ".gkknkkkkkkkkkg.",
    ".gknkkknnnnkkkg.",
    ".gkkkkkkkkkkkkg.",
    ".gkkkkkkkkkkkkg.",
    ".gggggggggggggg.",
    "................",
    "................",
    "................",
];

const JS: Sprite = [
    "................",
    ".yyyyyyyyyyyyyy.",
    ".yyyyyyyyyyyyyy.",
    ".yyyyyyyyyyyyyy.",
    ".yyyyyyyyyyyyyy.",
    ".yyyyyyyyyyyyyy.",
    ".yyyyyyyyyyyyyy.",
    ".yyyyyykkyykkky.",
    ".yyyyyykkykyyyy.",
    ".yyyyyykkykyyyy.",
    ".yyyyyykkyykkyy.",
    ".yyyyyykkyyyyky.",
    ".yyyykykkyyyyky.",
    ".yyyyykkyykkkyy.",
    ".yyyyyyyyyyyyyy.",
    "................",
];

const TS: Sprite = [
    "................",
    ".bbbbbbbbbbbbbb.",
    ".bbbbbbbbbbbbbb.",
    ".bbbbbbbbbbbbbb.",
    ".bbbbbbbbbbbbbb.",
    ".bbbbbbbbbbbbbb.",
    ".bbbbbbbbbbbbbb.",
    ".bbbwwwwwbbwwwb.",
    ".bbbbbwbbbwbbbb.",
    ".bbbbbwbbbwbbbb.",
    ".bbbbbwbbbbwwbb.",
    ".bbbbbwbbbbbbwb.",
    ".bbbbbwbbbbbbwb.",
    ".bbbbbwbbbwwwbb.",
    ".bbbbbbbbbbbbbb.",
    "................",
];

const REACT: Sprite = [
    "................",
    "....cc....cc....",
    "...cccc..cccc...",
    "...cc..cc..cc...",
    "...c...cc...c...",
    "....cccccccc....",
    ".cccc..cc..cccc.",
    "cc...cccccc...cc",
    "cc...cccccc...cc",
    ".cccc..cc..cccc.",
    "....cccccccc....",
    "...c...cc...c...",
    "...cc..cc..cc...",
    "...cccc..cccc...",
    "....cc....cc....",
    "................",
];

const HTML: Sprite = [
    "................",
    ".OOOOOOOooooooo.",
    ".OOOOOOOooooooo.",
    ".OOOOwwwwwooooo.",
    ".OOOOwOOooooooo.",
    ".OOOOwwwwoooooo.",
    ".OOOOOOOowooooo.",
    ".OOOOOOOowooooo.",
    ".OOOOwOOowooooo.",
    ".OOOOOwwwoooooo.",
    "..OOOOOOoooooo..",
    "..OOOOOOoooooo..",
    "...OOOOOooooo...",
    "....OOOOoooo....",
    "......OOoo......",
    "................",
];

const CSS: Sprite = [
    "................",
    ".BBBBBBBbbbbbbb.",
    ".BBBBBBBbbbbbbb.",
    ".BBBBwwwwbbbbbb.",
    ".BBBBBBBbwbbbbb.",
    ".BBBBBBwwbbbbbb.",
    ".BBBBBBBbwbbbbb.",
    ".BBBBBBBbwbbbbb.",
    ".BBBBwBBbwbbbbb.",
    ".BBBBBwwwbbbbbb.",
    "..BBBBBBbbbbbb..",
    "..BBBBBBbbbbbb..",
    "...BBBBBbbbbb...",
    "....BBBBbbbb....",
    "......BBbb......",
    "................",
];

const JAVA: Sprite = [
    "................",
    ".......r...r....",
    "......r...r.....",
    ".......r...r....",
    "......r...r.....",
    "................",
    "..WWWWWWWWWWW...",
    "..bDDDDDDDDDbbb.",
    "..bbbbbbbbbbb.b.",
    "..bbbbbbbbbbb.b.",
    "..bbbbbbbbbbbbb.",
    "...bbbbbbbbb....",
    "....BBBBBBB.....",
    ".BBBBBBBBBBBBB..",
    "................",
    "................",
];

const KOTLIN: Sprite = [
    "................",
    ".ppppoooooooooo.",
    ".pppppoooooooo..",
    ".ppppppoooooo...",
    ".vppppppoooo....",
    ".vvppppppoo.....",
    ".vvvpppppp......",
    ".vvvvpppp.......",
    ".vvvvvppp.......",
    ".vvvvvvppp......",
    ".vvvvvvvppp.....",
    ".vvvvvvvvppp....",
    ".vvvvvvvvvppp...",
    ".vvvvvvvvvvppp..",
    ".vvvvvvvvvvvppp.",
    "................",
];

const SCALA: Sprite = [
    "................",
    "................",
    ".....rrrrrrrrr..",
    "....rrrrrrrrr...",
    "...RRRRRRRRR....",
    "................",
    ".....rrrrrrrrr..",
    "....rrrrrrrrr...",
    "...RRRRRRRRR....",
    "................",
    ".....rrrrrrrrr..",
    "....rrrrrrrrr...",
    "...RRRRRRRRR....",
    "................",
    "................",
    "................",
];

const RUBY: Sprite = [
    "................",
    "................",
    "...RRRRRRRRRR...",
    "..RrmmrrrrmmrR..",
    ".RrmmrrrrrrmmrR.",
    "RRRRRRRRRRRRRRRR",
    ".RrrrrrmmrrrrrR.",
    "..RrrrrmmrrrrR..",
    "...RrrrmmrrrR...",
    "....RrrmmrrR....",
    ".....RrmmrR.....",
    "......RmmR......",
    ".......RR.......",
    "................",
    "................",
    "................",
];

const PHP: Sprite = [
    "................",
    "................",
    "................",
    ".....llllll.....",
    "..llllllllllll..",
    ".llllllllllllll.",
    "llSSllSlllSSllll",
    "llSlSlSlllSlSlll",
    "llSSllSSllSSllll",
    "llSlllSlSlSlllll",
    ".lSlllSlSlSllll.",
    "..llllllllllll..",
    ".....llllll.....",
    "................",
    "................",
    "................",
];

const LUA: Sprite = [
    ".............BB.",
    "............BBBB",
    "............BBBB",
    "....BBBBBB...BB.",
    "..BBBBBBBBBB....",
    "..BBBBBBwwwB....",
    ".BBBBBBBwwwBB...",
    ".BBBBBBBwwwBB...",
    ".BBBBBBBBBBBB...",
    ".BBBBBBBBBBBB...",
    ".BBBBBBBBBBBB...",
    ".BBBBBBBBBBBB...",
    "..BBBBBBBBBB....",
    "..BBBBBBBBBB....",
    "....BBBBBB......",
    "................",
];

const SWIFT: Sprite = [
    "................",
    "..oooooooooooo..",
    ".oooooooooooooo.",
    ".oooooooowooooo.",
    ".roooooooowwooo.",
    ".rrwooooooowwoo.",
    ".rrrwwoooooowoo.",
    ".rrrrwwwoooowwo.",
    ".rrrrrwwwwwowwo.",
    ".rrrrrrowwwwwwo.",
    ".rwrrrrrwwwwwwo.",
    ".rrwwwwwwwwwwoo.",
    ".rrrrwwwwwwoowo.",
    ".rrrrrrrrrroooo.",
    "..rrrrrrrrrroo..",
    "................",
];

const ZIG: Sprite = [
    "................",
    "................",
    "..oooooooooooo..",
    "..OOOOOOOOOOOO..",
    "..........ooo...",
    ".........ooo....",
    "........ooo.....",
    ".......ooo......",
    "......ooo.......",
    ".....ooo........",
    "....ooo.........",
    "...ooo..........",
    "..oooooooooooo..",
    "..OOOOOOOOOOOO..",
    "................",
    "................",
];

const ASM: Sprite = [
    "................",
    "....a.a.a.a.....",
    "....a.a.a.a.....",
    "...sssssssss....",
    ".aasssssssssaa..",
    "...ssgggggss....",
    ".aassgWGGgssaa..",
    "...ssgGGGgss....",
    ".aassgGGGgssaa..",
    "...ssgggggss....",
    ".aasssssssssaa..",
    "...sssssssss....",
    "....a.a.a.a.....",
    "....a.a.a.a.....",
    "................",
    "................",
];

const WASM: Sprite = [
    "................",
    ".vvvvv....vvvvv.",
    ".vvvvvv..vvvvvv.",
    ".vvvvvvvvvvvvvv.",
    ".vvvvvvvvvvvvvv.",
    ".vvvvvvvvvvvvvv.",
    ".vvvvvvvvvvvvvv.",
    ".vvvvvvvvvvvvvv.",
    ".vvwvvvwvvwwvvv.",
    ".vvwvvvwvwvvwvv.",
    ".vvwvwvwvwwwwvv.",
    ".vvwwwwwvwvvwvv.",
    ".vvvwvwvvwvvwvv.",
    ".vvvvvvvvvvvvvv.",
    ".vvvvvvvvvvvvvv.",
    "................",
];

const GO: Sprite = [
    "................",
    "..bb........bb..",
    ".bcbbbbbbbbbbcb.",
    ".bbwwwbbbbwwwbb.",
    "bbwwwwwbbwwwwwbb",
    "bbwwkkwbbwkkwwbb",
    "bbwwkkwbbwkkwwbb",
    "bbbwwwbbbbwwwbbb",
    "bbbbbttkkttbbbbb",
    "bbbbbttttttbbbbb",
    "bbbbbbbwwbbbbbbb",
    ".bbbbbbwwbbbbbb.",
    ".bbbbbbbbbbbbbb.",
    "..bbbbbbbbbbbb..",
    "....bbbbbbbb....",
    "................",
];

const JSON: Sprite = [
    "................",
    "................",
    "...aaa....aaa...",
    "..aa........aa..",
    "..aa........aa..",
    "..aa........aa..",
    "..aa........aa..",
    ".aa..........aa.",
    "..aa........aa..",
    "..aa........aa..",
    "..aa..a..a..aa..",
    "..aa........aa..",
    "...aaa....aaa...",
    "................",
    "................",
    "................",
];

const CONFIG: Sprite = [
    "......WWWW......",
    "......WWWW......",
    "...WW.WWWW.gg...",
    "..WWWWWWWggggg..",
    "..WWWWWWgggggg..",
    "...WWWWgggggg...",
    "WWWWWW....ggGGGG",
    "WWWWWg....gGGGGG",
    "WWWWgg....GGGGGG",
    "WWWggg....GGGGGG",
    "...gggggGGGGG...",
    "..gggggGGGGGGG..",
    "..ggggGGGGGGGG..",
    "...gg.GGGG.GG...",
    "......GGGG......",
    "......GGGG......",
];

const MARKDOWN: Sprite = [
    "................",
    "................",
    "................",
    ".wwwwwwwwwwwwww.",
    "wwwwwwwwwwwwwwww",
    "wwwwwwwwwwwwwwww",
    "wwSwwwSwwwwSwwww",
    "wwSSwSSwwwwSwwww",
    "wwSwSwSwwSSSSSww",
    "wwSwwwSwwwSSSwww",
    "wwSwwwSwwwwSwwww",
    "wwwwwwwwwwwwwwww",
    ".wwwwwwwwwwwwww.",
    "................",
    "................",
    "................",
];

const MAKE: Sprite = [
    ".........W......",
    "........WWW.....",
    ".......WWWgg....",
    "......WWWgg.....",
    ".....WWWgg......",
    "....WWWgg.......",
    "...WWWgg........",
    "..GWWggTT.......",
    ".GGGgg.tTT......",
    "GGGGG...tTT.....",
    ".GGG.....tTT....",
    "..G.......tTD...",
    "...........DDD..",
    "............DDD.",
    ".............DD.",
    "................",
];

const LOCK: Sprite = [
    "................",
    ".....GGGGGG.....",
    "....GG....GG....",
    "...GG......GG...",
    "...GG......GG...",
    "...GG......GG...",
    "..TTTTTTTTTTTT..",
    "..TyyyyyyyyyyT..",
    "..TaaaaaaaaaaT..",
    "..TaaaaDDaaaaT..",
    "..TaaaaDDaaaaT..",
    "..TaaaaDDaaaaT..",
    "..TaaaaaaaaaaT..",
    "..TOOOOOOOOOOT..",
    "..TTTTTTTTTTTT..",
    "................",
];

const GIT: Sprite = [
    ".......rr.......",
    "......wwrr......",
    ".....rwwrrr.....",
    "....rrwwrrrr....",
    "...rrrwwrrrrr...",
    "..rrrwwwwrrrrr..",
    ".rrrrwwwwwrrrrr.",
    "rrrrrrwwrwwwwrrr",
    "rrrrrrwwrrwwwwrr",
    ".rrrrrwwrrwwwwr.",
    "..rrrrwwrrrwwr..",
    "...rrwwwwrrrr...",
    "....rwwwwrrr....",
    ".....rwwrrr.....",
    "......rrrr......",
    ".......rr.......",
];

const DOCKER: Sprite = [
    "................",
    "..........bb....",
    "..........bb....",
    "................",
    "....bb.bb.bb....",
    "....bb.bb.bb....",
    "..............b.",
    ".bb.bb.bb.bb.bbb",
    ".bb.bb.bb.bb..b.",
    "bbbbbbbbbbbbbbb.",
    "bbwbbbbbbbbbbbb.",
    ".bbbbbbbbbbbbb..",
    "..bbbbbbbbbbb...",
    "....bbbbbbb.....",
    "................",
    "................",
];

const CARGO: Sprite = [
    "................",
    "................",
    ".DTTTTTTTTTTTTD.",
    ".TTTTTTTTTTTTTT.",
    ".TTtttDttDtTTTT.",
    ".TTtttDttDTTtTT.",
    ".TTtttDttTTttTT.",
    ".TTtttDtTTtttTT.",
    ".TTtttDTTDtttTT.",
    ".TTtttTTtDtttTT.",
    ".TTttTTttDtttTT.",
    ".TTTTTDttDtttTT.",
    ".TTTTTTTTTTTTTT.",
    ".DTTTTTTTTTTTTD.",
    "................",
    "................",
];

const LICENSE: Sprite = [
    "................",
    "..TTTTTTTTTTTT..",
    ".TttttttttttttT.",
    "..TTTTTTTTTTTT..",
    "...eeeeeeeeee...",
    "...ettttttttt...",
    "...eeeeeeeeee...",
    "...etttttteee...",
    "...eeeeeeeeee...",
    "...ettttttttt...",
    "...eeeeeeeeee...",
    "...ettttteeee...",
    "..TTTTTTTTTTTT..",
    ".TttttttttttttT.",
    "..TTTTTTTTTTTT..",
    "................",
];

const CERTIFICATE: Sprite = [
    "................",
    "................",
    ".GGGGGGGGGGGGGG.",
    ".GwwwwwwwwwwwwG.",
    ".GwggggggggggwG.",
    ".GwwwwwwwwwwwwG.",
    ".GwggggggwwwwwG.",
    ".GwwwwwwwrrrwwG.",
    ".GwgggggrryrrwG.",
    ".GwwwwwwryyyrwG.",
    ".GGGGGGGrryrrGG.",
    ".........rrr....",
    ".........R..R...",
    ".........R..R...",
    ".........R..R...",
    "................",
];

const IMAGE: Sprite = [
    "................",
    "................",
    "WWWWWWWWWWWWWWWW",
    "WbbbbbbbbbbbbbbW",
    "WbbbbbbbbbyyybbW",
    "WbbbbbbbbbyyybbW",
    "WbbbbNbbbbyyybbW",
    "WbbbNNNbbbbbbbbW",
    "WbbNNNNNbbbnbbbW",
    "WbNNNNNNNbnnnbbW",
    "WNNNNNNNNNnnnnbW",
    "WNNNNNNNNNNnnnnW",
    "WNNNNNNNNNNNnnnW",
    "WWWWWWWWWWWWWWWW",
    "................",
    "................",
];

const AUDIO: Sprite = [
    "................",
    "......pppppppp..",
    "......pppppppp..",
    "......p......p..",
    "......p......p..",
    "......p......p..",
    "......p......p..",
    "......p......p..",
    "......p......p..",
    "...pppp...pppp..",
    "..ppppp..ppppp..",
    "..pmppp..pmppp..",
    "..pppp...pppp...",
    "...pp.....pp....",
    "................",
    "................",
];

const VIDEO: Sprite = [
    "................",
    "................",
    ".wwkkwwkkwwkkww.",
    ".wkkwwkkwwkkwwk.",
    "................",
    ".kkwwkkwwkkwwkk.",
    ".kwwkkwwkkwwkkw.",
    ".ssssssssssssss.",
    ".sSSSSSSSSSSSSs.",
    ".sSGGGGGSSSSSSs.",
    ".sSSSSSSSSSSSSs.",
    ".sSGGGGGGGGSSSs.",
    ".sSSSSSSSSSSSSs.",
    ".ssssssssssssss.",
    "................",
    "................",
];

const ISO: Sprite = [
    ".......gg.......",
    "....ggWWWWgg....",
    "...gpppWWWWWg...",
    "..gccppWWWWWWg..",
    ".gccccpWWWWWWWg.",
    ".gccccpggWWWWWg.",
    ".WWWccggggWWWWW.",
    "gWWWWgg..ggWWWWg",
    "gWWWWgg..ggWWWWg",
    ".WWWWWggggyyWWW.",
    ".gWWWWWggWyyyyg.",
    ".gWWWWWWWWyyyyg.",
    "..gWWWWWWWWyyg..",
    "...gWWWWWWWWg...",
    "....ggWWWWgg....",
    ".......gg.......",
];

const PACKAGE: Sprite = [
    "................",
    ".......tt.......",
    ".....tttttt.....",
    "...tttttteett...",
    ".tttttteetttttt.",
    ".TTtteettttttDD.",
    ".TTTTttttttDDDD.",
    ".TTTTTTttDDDDDD.",
    ".TTTTTTTDDDDDDD.",
    ".TTTTTTTDDDDDDD.",
    ".TTTTTTTDDDDDDD.",
    ".TTTTTTTDDDDDDD.",
    "..TTTTTTDDDDDD..",
    "....TTTTDDDD....",
    "......TTDD......",
    "................",
];

const MODEL: Sprite = [
    "................",
    ".......cc.......",
    ".....cccccc.....",
    "...cccccccccc...",
    ".cccccccccccccc.",
    ".bbccccccccccBB.",
    ".bbbbccccccBBBB.",
    ".bbbbbbccBBBBBB.",
    ".bbbbbbbBBBBBBB.",
    ".bbbbbbbBBBBBBB.",
    ".bbbbbbbBBBBBBB.",
    ".bbbbbbbBBBBBBB.",
    "..bbbbbbBBBBBB..",
    "....bbbbBBBB....",
    "......bbBB......",
    "................",
];

const DATABASE: Sprite = [
    "................",
    "................",
    "...cccccccccc...",
    ".cccccccccccccc.",
    ".bBccccccccccBb.",
    ".bbbBBBBBBBBbbb.",
    ".BbbbbbbbbbbbbB.",
    ".BBbbbbbbbbbbBB.",
    ".bbBBBBBBBBBBbb.",
    ".bbbbbbbbbbbbbb.",
    ".BbbbbbbbbbbbbB.",
    "..BBbbbbbbbbBB..",
    "....BBBBBBBB....",
    "................",
    "................",
    "................",
];

const PRESENTATION: Sprite = [
    "................",
    ".......GG.......",
    "GGGGGGGGGGGGGGGG",
    ".wwwwwwwwwwwwww.",
    ".wwwwwwwwwwaaww.",
    ".wwwwnnwwwwaaww.",
    ".wwwwnnwwwwaaww.",
    ".wwwwnnwwwwaaww.",
    ".wbbwnnwwwwaaww.",
    ".wbbwnnwrrwaaww.",
    ".wbbwnnwrrwaaww.",
    ".WWWWWWWWWWWWWW.",
    "GGGGGGGGGGGGGGGG",
    ".......GG.......",
    ".....GG..GG.....",
    "....GG....GG....",
];

const EBOOK: Sprite = [
    "................",
    "...RRRRRRRRRR...",
    "..RrrrrrrrrrrR..",
    "..RrrrrrrrrrrRe.",
    "..RraaaaaaaarRe.",
    "..RrrrrrrrrrrRe.",
    "..RraaaaaarrrRe.",
    "..RrrrrrrrrrrRe.",
    "..RrrrrrrrrrrRe.",
    "..RrrrrrrrrrrRe.",
    "..RrrrrrrrrrrRe.",
    "..RrrrrrrrrrrRe.",
    "..RRRRRRRRRRRRe.",
    "...eeeeeeeeeeee.",
    "................",
    "................",
];

const FONT: Sprite = [
    "................",
    "................",
    "................",
    "....p...........",
    "...ppp..........",
    "...ppp..........",
    "..pp.pp.........",
    "..pp.pp.........",
    ".pp...pp...mmm..",
    ".ppppppp......m.",
    "pp.....pp..mmmm.",
    "pp.....pp.m...m.",
    "ppp...ppp..mmmm.",
    "................",
    "................",
    "................",
];

const TORRENT: Sprite = [
    "................",
    "......nnnN......",
    "......nnnN......",
    "......nnnN......",
    "......nnnN......",
    "......nnnN......",
    "..nnnnnnnnnnNN..",
    "...nnnnnnnnNN...",
    "....nnnnnnNN....",
    ".....nnnnNN.....",
    "......nnNN......",
    ".......NN.......",
    "g..............g",
    "g..............g",
    "gggggggggggggggg",
    "................",
];

const SUBTITLE: Sprite = [
    "................",
    "................",
    "................",
    ".wwwwwwwwwwwwww.",
    "wwwwwwwwwwwwwwww",
    "wwwwwwwwwwwwwwww",
    "wwwwSSSwwwSSSwww",
    "wwwSwwwwwSwwwwww",
    "wwwSwwwwwSwwwwww",
    "wwwSwwwwwSwwwwww",
    "wwwwSSSwwwSSSwww",
    "wwwwwwwwwwwwwwww",
    ".wwwwwwwwwwwwww.",
    "................",
    "................",
    "................",
];

const EXEC: Sprite = [
    "................",
    "....NNNNNNNN....",
    "...NNnnnnnnNN...",
    "..NnnnnnnnnnnN..",
    ".NNnnnnnnnnnnNN.",
    ".NnnnnwnnnnnnnN.",
    ".NnnnnwwwnnnnnN.",
    ".NnnnnwwwwwnnnN.",
    ".NnnnnwwwwwnnnN.",
    ".NnnnnwwwnnnnnN.",
    ".NnnnnwnnnnnnnN.",
    ".NNnnnnnnnnnnNN.",
    "..NnnnnnnnnnnN..",
    "...NNnnnnnnNN...",
    "....NNNNNNNN....",
    "................",
];

/// an object file is a brick: the linker snaps them together.
const OBJECT: Sprite = [
    "................",
    "................",
    "...aaaa..aaaa...",
    "...oooo..oooo...",
    "...OooO..OooO...",
    ".aaaaaaaaaaaaaa.",
    ".aooooooooooooO.",
    ".aooooooooooooO.",
    ".aooooooooooooO.",
    ".aooooooooooooO.",
    ".aooooooooooooO.",
    ".aooooooooooooO.",
    ".OOOOOOOOOOOOOO.",
    ".DDDDDDDDDDDDDD.",
    "................",
    "................",
];

/// a library, as in a shelf of books.
const LIBRARY: Sprite = [
    "................",
    "................",
    "....bb..........",
    "..rrbb..aa......",
    "..rrbbnnaa..mm..",
    "..eebbnnTTvvmm..",
    "..rrbbeeaavvmm..",
    "..rrbbnnaavvRR..",
    "..rrbbnnaawwmm..",
    "..rrccnnaavvmm..",
    "..rrbbnnaavvmm..",
    "..rrbbnnaavvmm..",
    "..rrbbnnaavvmm..",
    ".TTTTTTTTTTTTTT.",
    ".DDDDDDDDDDDDDD.",
    "................",
];

/// a target and the files it depends on. dlls borrow it too: dynamic *link* library.
const DEPFILE: Sprite = [
    "................",
    "................",
    "......bbbb......",
    "......bwwb......",
    "......bbbb......",
    ".......gg.......",
    ".......gg.......",
    "..gggggggggggg..",
    "..gg...gg...gg..",
    "..gg...gg...gg..",
    ".aaaa.nnnn.mmmm.",
    ".awwa.nwwn.mwwm.",
    ".aaaa.nnnn.mmmm.",
    "................",
    "................",
    "................",
];

/// raw binary / firmware: a chip with its bits showing.
const BINARY: Sprite = [
    "................",
    "................",
    "...ssss..ssss...",
    ".WWsSSSssSSSsWW.",
    "...sSgSSSSSSs...",
    ".WWsSSnSnnnSsWW.",
    "...sSSnSnSnSs...",
    ".WWsSSnSnSnSsWW.",
    "...sSSnSnSnSs...",
    ".WWsSSnSnnnSsWW.",
    "...sSSSSSSSSs...",
    ".WWsSSSSSSSSsWW.",
    "...sSSSSSSSSs...",
    "...ssssssssss...",
    "................",
    "................",
];

#[cfg(test)]
mod tests {
    use super::{FILE, IconTheme, Kind, SPRITE_W, art, glyph, kind, pixel_rgb, sprite};
    use crate::entry::Entry;
    use std::path::PathBuf;

    fn file(name: &str) -> Entry {
        Entry {
            name: name.to_string(),
            path: PathBuf::from(name),
            is_dir: false,
            is_symlink: false,
            is_exec: false,
            size: 0,
            mode: 0,
            uid: 0,
            gid: 0,
            mtime: None,
            looks_binary: false,
        }
    }

    #[test]
    fn recognizes_more_file_types() {
        let cases = [
            ("main.cs", Kind::CSharp),
            ("app.jsx", Kind::React),
            ("index.html", Kind::Html),
            ("style.scss", Kind::Css),
            ("Main.java", Kind::Java),
            ("main.kt", Kind::Kotlin),
            ("script.lua", Kind::Lua),
            ("kernel.zig", Kind::Zig),
            ("boot.s", Kind::Asm),
            ("start.S", Kind::Asm),
            ("kernel.asm", Kind::Asm),
            ("main.o", Kind::Object),
            ("driver.ko", Kind::Object),
            ("libfoo.a", Kind::Library),
            ("libfoo.so", Kind::Library),
            ("libc.so.6", Kind::Library),
            ("libssl.so.3.0.2", Kind::Library),
            ("user32.dll", Kind::Dll),
            ("liblazyfm-1234abcd.rlib", Kind::Library),
            ("lazyfm-1234abcd.rmeta", Kind::Library),
            ("lazyfm.d", Kind::Depfile),
            ("firmware.bin", Kind::Binary),
            ("module.wasm", Kind::Wasm),
            ("query.sql", Kind::Sql),
            ("data.sqlite3", Kind::Database),
            ("budget.xlsx", Kind::Spreadsheet),
            ("report.docx", Kind::Document),
            ("slides.pptx", Kind::Presentation),
            ("font.woff2", Kind::Font),
            ("mesh.glb", Kind::Model),
            ("linux.pkg.tar.zst", Kind::Package),
        ];

        for (name, expected) in cases {
            let entry = file(name);
            assert_eq!(kind(&entry), expected, "{name}");
            assert!(!std::ptr::eq(art(&entry), &FILE), "{name} has no sprite");
            for theme in [IconTheme::Ascii, IconTheme::Nerd, IconTheme::Emoji] {
                assert!(!glyph(theme, &entry).is_empty(), "{name} has no glyph");
            }
        }
    }

    #[test]
    fn recognizes_project_dotfiles_and_special_names() {
        for (name, expected) in [
            (".gitignore", Kind::Git),
            ("Dockerfile", Kind::Docker),
            ("Cargo.toml", Kind::Cargo),
            ("LICENSE", Kind::License),
            ("Makefile", Kind::Make),
            ("GNUmakefile", Kind::Make),
        ] {
            assert_eq!(kind(&file(name)), expected, "{name}");
        }
    }

    #[test]
    fn obj_is_a_model_when_text_and_an_object_file_when_binary() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("lazyfm-obj-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("teapot.obj"), b"# blender\nv 0 0 0\nf 1 2 3\n").unwrap();
        // start of a real x86-64 COFF header: machine 0x8664, 3 sections, ...
        std::fs::write(
            dir.join("main.obj"),
            [0x64, 0x86, 0x03, 0x00, 0x5e, 0x1f, 0, 0],
        )
        .unwrap();
        std::fs::write(dir.join("EMPTY.OBJ"), b"").unwrap();
        // a fifo must not be opened, or listing the folder would hang.
        let fifo = std::ffi::CString::new(dir.join("pipe.obj").to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o644) }, 0);

        let entries = crate::entry::read_dir(&dir, false).unwrap();
        let kind = |name: &str| {
            let e = entries.iter().find(|e| e.name == name).unwrap();
            kind(e)
        };
        assert_eq!(kind("teapot.obj"), Kind::Model);
        assert_eq!(kind("main.obj"), Kind::Object);
        assert_eq!(kind("EMPTY.OBJ"), Kind::Model);
        assert_eq!(kind("pipe.obj"), Kind::Model);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn symlink_to_directory_keeps_its_link_icon() {
        let mut entry = file("shortcut");
        entry.is_symlink = true;
        entry.is_dir = true;
        assert_eq!(kind(&entry), Kind::Symlink);
        assert_eq!(glyph(IconTheme::Ascii, &entry), "[->]");
    }

    #[test]
    fn every_sprite_is_16x16_and_uses_the_palette() {
        let keys = Kind::ALL;
        for key in keys {
            for (y, row) in sprite(key).iter().enumerate() {
                assert_eq!(row.chars().count(), SPRITE_W, "{key:?} row {y}");
                for c in row.chars() {
                    assert!(c == '.' || pixel_rgb(c).is_some(), "{key:?} row {y}: '{c}'");
                }
            }
        }
    }
}
