//! Labs › Edge glow strings: the Labs card title and summary.
//!
//! Not yet reviewed by native speakers, like their neighbouring tables.

/// Columns: Polish, Chinese (Simplified), Japanese, German, Spanish, Ukrainian.
#[rustfmt::skip]
pub(super) const TRANSLATIONS: &[(&str, [&str; 6])] = &[
    ("Edge glow", ["Poświata krawędzi", "边缘光晕", "エッジグロー", "Randleuchten", "Brillo de borde", "Сяйво краю"]),
    ("Light the focused window's bottom edge in your theme's color while you speak", ["Podświetlaj dolną krawędź aktywnego okna kolorem motywu, gdy mówisz", "说话时以主题颜色点亮当前窗口的底边", "話している間、フォーカス中のウィンドウの下端をテーマの色で光らせます", "Lässt beim Sprechen die Unterkante des aktiven Fensters in der Farbe deines Designs leuchten", "Ilumina el borde inferior de la ventana activa con el color de tu tema mientras hablas", "Підсвічувати нижній край активного вікна кольором теми, поки ви говорите"]),
];

pub(super) const FRENCH: &[(&str, &str)] = &[
    ("Edge glow", "Halo de bord"),
    (
        "Light the focused window's bottom edge in your theme's color while you speak",
        "Illumine le bord inférieur de la fenêtre active aux couleurs de votre thème pendant que vous parlez",
    ),
];

pub(super) const PORTUGUESE: &[(&str, &str)] = &[
    ("Edge glow", "Brilho de borda"),
    (
        "Light the focused window's bottom edge in your theme's color while you speak",
        "Ilumine a borda inferior da janela ativa com a cor do seu tema enquanto você fala",
    ),
];

pub(super) const RUSSIAN: &[(&str, &str)] = &[
    ("Edge glow", "Свечение края"),
    (
        "Light the focused window's bottom edge in your theme's color while you speak",
        "Подсвечивать нижний край активного окна цветом темы, пока вы говорите",
    ),
];

pub(super) const HUNGARIAN: &[(&str, &str)] = &[
    ("Edge glow", "Szegélyfény"),
    (
        "Light the focused window's bottom edge in your theme's color while you speak",
        "Beszéd közben a téma színében világítja meg az aktív ablak alsó szélét",
    ),
];

pub(super) const TURKISH: &[(&str, &str)] = &[
    ("Edge glow", "Kenar parıltısı"),
    (
        "Light the focused window's bottom edge in your theme's color while you speak",
        "Konuşurken etkin pencerenin alt kenarını temanızın rengiyle aydınlatın",
    ),
];
