//! Built-in file categories (extension -> category id).

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct CategoryDef {
    pub id: &'static str,
    /// Chinese display label, also used as the default folder name.
    pub label: &'static str,
    pub exts: &'static [&'static str],
}

pub const CATEGORIES: &[CategoryDef] = &[
    CategoryDef {
        id: "images",
        label: "图片",
        exts: &[
            "png", "jpg", "jpeg", "gif", "bmp", "webp", "svg", "ico", "tif", "tiff", "heic", "avif",
        ],
    },
    CategoryDef {
        id: "documents",
        label: "文档",
        exts: &[
            "doc", "docx", "pdf", "txt", "md", "rtf", "odt", "wps", "epub",
        ],
    },
    CategoryDef {
        id: "spreadsheets",
        label: "表格",
        exts: &["xls", "xlsx", "csv", "ods", "et"],
    },
    CategoryDef {
        id: "presentations",
        label: "演示",
        exts: &["ppt", "pptx", "odp", "dps", "key"],
    },
    CategoryDef {
        id: "videos",
        label: "视频",
        exts: &[
            "mp4", "mov", "avi", "mkv", "wmv", "flv", "webm", "m4v", "mpg", "mpeg", "ts",
        ],
    },
    CategoryDef {
        id: "audio",
        label: "音频",
        exts: &["mp3", "wav", "flac", "aac", "ogg", "m4a", "wma", "opus"],
    },
    CategoryDef {
        id: "archives",
        label: "压缩包",
        exts: &["zip", "rar", "7z", "tar", "gz", "bz2", "xz", "tgz"],
    },
    CategoryDef {
        id: "programs",
        label: "程序",
        exts: &["exe", "com", "bat", "cmd", "ps1"],
    },
    CategoryDef {
        id: "shortcuts",
        label: "快捷方式",
        exts: &["lnk", "url"],
    },
    CategoryDef {
        id: "installers",
        label: "安装包",
        exts: &["msi", "msix", "appx", "apk", "dmg", "deb", "rpm"],
    },
    CategoryDef {
        id: "code",
        label: "代码",
        exts: &[
            "rs", "ts", "tsx", "js", "jsx", "py", "java", "c", "cpp", "h", "hpp", "cs", "go",
            "json", "xml", "yaml", "yml", "toml", "html", "css", "sh", "bat", "ps1", "sql",
        ],
    },
    CategoryDef {
        id: "fonts",
        label: "字体",
        exts: &["ttf", "otf", "woff", "woff2", "fon"],
    },
    CategoryDef {
        id: "design",
        label: "设计",
        exts: &["fig", "sketch", "xd", "ai", "psd", "eps", "indd", "cdr"],
    },
    CategoryDef {
        id: "other",
        label: "其他",
        exts: &[],
    },
];

/// Returns the built-in category id for an extension (with or without dot).
pub fn category_of(ext: &str) -> &'static str {
    let e = ext.trim_start_matches('.').to_ascii_lowercase();
    for c in CATEGORIES {
        if c.exts.contains(&e.as_str()) {
            return c.id;
        }
    }
    "other"
}

pub fn label_of(id: &str) -> &'static str {
    CATEGORIES
        .iter()
        .find(|c| c.id == id)
        .map(|c| c.label)
        .unwrap_or("其他")
}

pub fn extensions_of(id: &str) -> &'static [&'static str] {
    CATEGORIES
        .iter()
        .find(|c| c.id == id)
        .map(|c| c.exts)
        .unwrap_or(&[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_known_extensions() {
        assert_eq!(category_of("PNG"), "images");
        assert_eq!(category_of(".jpg"), "images");
        assert_eq!(category_of("pdf"), "documents");
        assert_eq!(category_of("rs"), "code");
        assert_eq!(category_of("exe"), "programs");
        assert_eq!(category_of("lnk"), "shortcuts");
        assert_eq!(category_of("msi"), "installers");
        assert_eq!(category_of("unknown-ext"), "other");
        assert_eq!(label_of("images"), "图片");
    }
}
