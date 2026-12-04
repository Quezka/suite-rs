//! stagno's memes: ducks, captions, loading lines ; all generated, no pictures (= python `memes.py`)

pub struct Meme {
    pub emoji: &'static str,
    /// (en, it)
    pub top: (&'static str, &'static str),
    pub bottom: (&'static str, &'static str),
}

pub const MEMES: [Meme; 12] = [
    Meme { emoji: "🦆", top: ("ME: I'LL USE HTTP", "IO: USO HTTP"), bottom: ("THE DUCK: NO", "LA PAPERA: NO") },
    Meme { emoji: "🦆", top: ("404", "404"), bottom: ("DUCK NOT FOUND", "PAPERA NON TROVATA") },
    Meme { emoji: "🦆", top: ("104", "104"), bottom: ("THE DUCK IS ON LEAVE", "LA PAPERA È IN PERMESSO") },
    Meme { emoji: "🫖", top: ("418", "418"), bottom: ("I'M A TEAPOT, QUACK", "SONO UNA TEIERA, QUACK") },
    Meme { emoji: "🐥", top: ("WHEN THE RELAY IS UP", "QUANDO IL RELAY FUNZIONA"), bottom: ("QUACK QUACK QUACK", "QUACK QUACK QUACK") },
    Meme { emoji: "🦆", top: ("ONE SERVER", "UN SOLO SERVER"), bottom: ("INFINITE DUCKS", "PAPERE INFINITE") },
    Meme { emoji: "🍞", top: ("THEY CALL IT A CACHE", "LO CHIAMANO CACHE"), bottom: ("I CALL IT BREADCRUMBS", "IO LO CHIAMO PANE PER LE PAPERE") },
    Meme { emoji: "🦆", top: ("REVERSE TUNNEL?", "TUNNEL INVERSO?"), bottom: ("THE DUCK DIVES FIRST", "LA PAPERA SI IMMERGE PRIMA") },
    Meme { emoji: "🌊", top: ("NAT: YOU SHALL NOT PASS", "NAT: NON PASSERAI"), bottom: ("DUCK: *SWIMS UNDER*", "PAPERA: *PASSA SOTTO*") },
    Meme { emoji: "🦆", top: ("DNS IS DOWN", "IL DNS È GIÙ"), bottom: ("IT'S ALWAYS THE DUCK", "È SEMPRE COLPA DELLA PAPERA") },
    Meme { emoji: "🦢", top: ("SWAN STARTUP", "STARTUP DI CIGNI"), bottom: ("UGLY DUCKLING 2.0", "BRUTTO ANATROCCOLO 2.0") },
    Meme { emoji: "🦆", top: ("ENCRYPTION?", "CIFRATURA?"), bottom: ("NEXT VERSION, PROMISE", "PROSSIMA VERSIONE, PROMESSO") },
];

pub const LOADING_EN: [&str; 5] = ["Quacking…", "Waddling to the relay…", "Asking the pond…", "Paddling…", "Ruffling feathers…"];
pub const LOADING_IT: [&str; 5] = ["Quackando…", "Sguazzando verso il relay…", "Chiedendo allo stagno…", "Pagaiando…", "Arruffando le piume…"];
pub const LOADING_RU: [&str; 4] = ["Крякаем…", "Плывём к ретранслятору…", "Спрашиваем у пруда…", "Гребём лапками…"];

/// (top, bottom) ; no caption in lang -> english
pub fn caption(m: &Meme, lang: &str) -> (&'static str, &'static str) {
    if lang == "it" { (m.top.1, m.bottom.1) } else { (m.top.0, m.bottom.0) }
}

pub fn loading_line(lang: &str, n: usize) -> &'static str {
    match lang {
        "it" => LOADING_IT[n % LOADING_IT.len()],
        "ru" => LOADING_RU[n % LOADING_RU.len()],
        _ => LOADING_EN[n % LOADING_EN.len()],
    }
}
