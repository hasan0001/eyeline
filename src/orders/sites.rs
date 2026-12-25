//! Pages that people call by a name.

use super::words::{Word, begins};

pub struct Site {
    /// How it may be written down, the first one as people know it.
    pub names: &'static [&'static str],
    pub shown: &'static str,
    pub url: &'static str,
    /// Where it shows what it finds, with the words at the end.
    pub search: Option<&'static str>,
}

const fn site(
    names: &'static [&'static str],
    shown: &'static str,
    url: &'static str,
    search: Option<&'static str>,
) -> Site {
    Site { names, shown, url, search }
}

pub const WEB: &str = "https://www.google.com/search?q=";

/// The site whose name stands at the beginning, and how many words that takes.
pub fn named(words: &[Word]) -> Option<(&'static Site, usize)> {
    let fits = SITES.iter().filter_map(|site| Some((site, begins(words, site.names)?)));
    fits.max_by_key(|(_, count)| *count)
}

/// The words as they stand in an address.
pub fn encoded(text: &str) -> String {
    let one = |byte: u8| match byte {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(byte).to_string(),
        other => format!("%{other:02X}"),
    };
    text.bytes().map(one).collect()
}

/// Names that are also words of everyday life, such as "medium", "indeed" or "maps", are left out.
#[rustfmt::skip]
pub const SITES: &[Site] = &[
    site(&["youtube", "you tube"], "YouTube", "https://www.youtube.com/", Some("https://www.youtube.com/results?search_query=")),
    site(&["youtube studio", "you tube studio"], "YouTube Studio", "https://studio.youtube.com/", None),
    site(&["youtube music", "you tube music"], "YouTube Music", "https://music.youtube.com/", Some("https://music.youtube.com/search?q=")),
    site(&["google"], "Google", "https://www.google.com/", Some(WEB)),
    site(&["gmail", "g mail", "google mail"], "Gmail", "https://mail.google.com/", Some("https://mail.google.com/mail/#search/")),
    site(&["google drive"], "Google Drive", "https://drive.google.com/", Some("https://drive.google.com/drive/search?q=")),
    site(&["google docs"], "Google Docs", "https://docs.google.com/document/", None),
    site(&["google sheets"], "Google Sheets", "https://docs.google.com/spreadsheets/", None),
    site(&["google slides"], "Google Slides", "https://docs.google.com/presentation/", None),
    site(&["google calendar"], "Google Calendar", "https://calendar.google.com/", None),
    site(&["google maps"], "Google Maps", "https://www.google.com/maps", Some("https://www.google.com/maps/search/?api=1&query=")),
    site(&["google images"], "Google Images", "https://images.google.com/", Some("https://www.google.com/search?udm=2&q=")),
    site(&["google translate"], "Google Translate", "https://translate.google.com/", None),
    site(&["google photos"], "Google Photos", "https://photos.google.com/", None),
    site(&["google news"], "Google News", "https://news.google.com/", None),
    site(&["google analytics"], "Google Analytics", "https://analytics.google.com/", None),
    site(&["google ads"], "Google Ads", "https://ads.google.com/", None),
    site(&["google search console"], "Google Search Console", "https://search.google.com/search-console", None),
    site(&["google ai studio", "ai studio"], "Google AI Studio", "https://aistudio.google.com/", None),
    site(&["whatsapp", "whats app", "whatsapp web", "whats app web"], "WhatsApp Web", "https://web.whatsapp.com/", None),
    site(&["linkedin", "linked in"], "LinkedIn", "https://www.linkedin.com/", None),
    site(&["facebook", "face book"], "Facebook", "https://www.facebook.com/", None),
    site(&["instagram"], "Instagram", "https://www.instagram.com/", None),
    site(&["tiktok", "tik tok"], "TikTok", "https://www.tiktok.com/", None),
    site(&["twitter"], "X", "https://x.com/", None),
    site(&["reddit"], "Reddit", "https://www.reddit.com/", Some("https://www.reddit.com/search/?q=")),
    site(&["pinterest"], "Pinterest", "https://www.pinterest.com/", Some("https://www.pinterest.com/search/pins/?q=")),
    site(&["github", "git hub"], "GitHub", "https://github.com/", Some("https://github.com/search?q=")),
    site(&["stack overflow", "stackoverflow"], "Stack Overflow", "https://stackoverflow.com/", Some("https://stackoverflow.com/search?q=")),
    site(&["wikipedia"], "Wikipedia", "https://www.wikipedia.org/", Some("https://en.wikipedia.org/w/index.php?search=")),
    site(&["amazon"], "Amazon", "https://www.amazon.com/", Some("https://www.amazon.com/s?k=")),
    site(&["ebay", "e bay"], "eBay", "https://www.ebay.com/", Some("https://www.ebay.com/sch/i.html?_nkw=")),
    site(&["netflix"], "Netflix", "https://www.netflix.com/", Some("https://www.netflix.com/search?q=")),
    site(&["twitch"], "Twitch", "https://www.twitch.tv/", Some("https://www.twitch.tv/search?term=")),
    site(&["spotify"], "Spotify", "https://open.spotify.com/", None),
    site(&["figma"], "Figma", "https://www.figma.com/files", None),
    site(&["canva"], "Canva", "https://www.canva.com/", None),
    site(&["clickup", "click up"], "ClickUp", "https://app.clickup.com/", None),
    site(&["notion"], "Notion", "https://www.notion.so/", None),
    site(&["trello"], "Trello", "https://trello.com/", None),
    site(&["dropbox"], "Dropbox", "https://www.dropbox.com/home", None),
    site(&["chatgpt", "chat gpt"], "ChatGPT", "https://chatgpt.com/", None),
    site(&["claude ai"], "Claude", "https://claude.ai/", None),
    site(&["upwork"], "Upwork", "https://www.upwork.com/", None),
    site(&["fiverr"], "Fiverr", "https://www.fiverr.com/", None),
    site(&["paypal", "pay pal"], "PayPal", "https://www.paypal.com/", None),
    site(&["shopify"], "Shopify", "https://admin.shopify.com/", None),
    site(&["wordpress"], "WordPress", "https://wordpress.com/", None),
    site(&["cloudflare"], "Cloudflare", "https://dash.cloudflare.com/", None),
    site(&["vercel"], "Vercel", "https://vercel.com/dashboard", None),
    site(&["hacker news"], "Hacker News", "https://news.ycombinator.com/", None),
    site(&["outlook web"], "Outlook", "https://outlook.live.com/mail/", None),
    site(&["icloud"], "iCloud", "https://www.icloud.com/", None),
];
