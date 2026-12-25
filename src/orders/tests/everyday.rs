//! What people say to a computer on an ordinary day: what needs no AI, app by app, and what must be left to it in all of them.

use super::*;

const HERE: &[&str] = &[
    "Helium",
    "Firefox",
    "Google Chrome",
    "Finder",
    "Notes",
    "Mail",
    "Spotify",
    "Slack",
    "Calendar",
    "Calculator",
    "App Store",
    "System Settings",
    "Microsoft Word",
    "Microsoft PowerPoint",
];

fn with(front: &str) -> Told {
    Told { apps: HERE, ..told(front, false) }
}

/// What the engine says that it has done, and "..." if the AI gets the rest.
fn done(front: &str, text: &str) -> Option<String> {
    let Reading::Known(known) = super::read(text, true, &with(front)) else { return None };
    Some(known.done + if known.rest < text.len() { " ..." } else { "" })
}

fn is_done(front: &str, what: &str, says: &[&str]) {
    for text in says {
        for text in [text.to_string(), format!("Um, can you {text}, please?")] {
            assert_eq!(done(front, &text).as_deref(), Some(what), "{text:?} in {front}");
        }
    }
}

/// The keys that a sentence presses, such as "shift+t".
fn keys(front: &str, text: &str) -> Vec<String> {
    let one = |step: &Value| {
        let held = step["modifiers"].as_array().into_iter().flatten().chain([&step["key"]]);
        held.map(|key| key.as_str().unwrap()).collect::<Vec<_>>().join("+")
    };
    known(&with(front), text).steps.iter().map(one).collect()
}

#[test]
fn a_page_is_opened_however_somebody_asks_for_it() {
    is_done(
        "Notes",
        "opened YouTube in a new tab",
        &[
            "open YouTube real quick",
            "please open YouTube",
            "go ahead and open YouTube for me",
            "open, um, YouTube",
            "uh open YouTube",
            "open up YouTube on my computer",
            "load YouTube",
            "head over to YouTube",
            "go and open YouTube",
            "open a new tab with YouTube",
            "open a new tab for YouTube",
            "open YouTube in another tab",
            "open YouTube if you can",
            "open the YouTube website",
        ],
    );
    for text in [
        "open YouTube, thank you very much",
        "can we open YouTube?",
        "kindly open YouTube",
        "oh, open YouTube, will you",
    ] {
        assert_eq!(done("Notes", text).as_deref(), Some("opened YouTube in a new tab"), "{text}");
    }
    for (text, page) in [
        ("open Etsy", "https://www.etsy.com/"),
        ("open chat GPT", "https://chatgpt.com/"),
        ("go to Yahoo Mail", "https://mail.yahoo.com/"),
        ("show me the New York Times", "https://www.nytimes.com/"),
        ("open Google Meet", "https://meet.google.com/"),
    ] {
        is_page(text, page);
    }
}

#[test]
fn two_pages_or_apps_in_one_sentence_are_both_opened() {
    let both = "opened YouTube in a new tab and opened Gmail in a new tab";
    is_done("Notes", both, &["open YouTube and Gmail", "open YouTube and open Gmail", "open YouTube and then Gmail"]);
    is_done("Notes", "opened Netflix in a new tab and opened the app Spotify", &["open Netflix and Spotify"]);
    is_done(
        "Notes",
        "opened Google Docs in a new tab and opened Google Sheets in a new tab",
        &["open google docs and google sheets"],
    );
}

#[test]
fn sites_are_searched_for_what_is_not_there_already() {
    let search = |site: &str, words: &str| format!("searched {site} for {words:?}");
    let says = [
        "search YouTube for cooking videos",
        "search cooking videos on YouTube",
        "search for cooking videos on YouTube",
        "look for cooking videos on YouTube",
        "look up cooking videos on YouTube",
        "search up cooking videos on YouTube",
        "find cooking videos on YouTube",
        "find me cooking videos on YouTube",
        "open YouTube and search for cooking videos",
        "open YouTube and search cooking videos",
        "go to YouTube and look for cooking videos",
    ];
    is_done("Notes", &search("YouTube", "cooking videos"), &says);
    is_done(
        "Notes",
        &search("Google Maps", "Berlin"),
        &["find Berlin on Google Maps", "search Google Maps for Berlin"],
    );
    is_done("Notes", &search("Amazon", "red shoes"), &["find red shoes on Amazon", "open Amazon and search red shoes"]);
    is_done("Notes", &search("Etsy", "red shoes"), &["search Etsy for red shoes"]);
    let web = [
        "ask Google how old the universe is",
        "google how old the universe is",
        "do a Google search for how old the universe is",
    ];
    is_done("Notes", &search("the web", "how old the universe is"), &web);
    is_done(
        "Helium",
        &search("the web", "red shoes"),
        &["open a new tab and search red shoes", "search for red shoes online"],
    );
    let cats =
        ["google red cats for me", "search the web for red cats, thanks", "search for red cats on the internet for me"];
    is_done("Notes", &search("the web", "red cats"), &cats);
    is_done("Helium", "searched the page for \"refund\"", &["find the word refund", "look for refund on this page"]);
}

/// The app in front, what is done there, and how people say it.
type Said = (&'static str, &'static str, &'static [&'static str]);

#[rustfmt::skip]
const SHORTCUTS: &[Said] = &[
    ("Helium", "opened a new tab", &["open a new tab", "open another tab", "give me a new tab", "open up, uh, a new tab"]),
    ("Helium", "opened a private window", &["open an incognito window", "open a new private window", "open a private tab", "open incognito mode", "go incognito"]),
    ("Helium", "reloaded the page", &["reload", "refresh this", "reload it", "refresh my browser", "reload that page", "hit refresh"]),
    ("Helium", "opened the tab again that was closed last", &[
        "reopen the tab I just closed", "open the last closed tab", "bring back the tab I just closed", "bring that tab back", "reopen the last tab", "undo close tab",
    ]),
    ("Helium", "went back", &["go back to the previous page", "take me back to the previous page", "go one page back"]),
    ("Helium", "pressed the shortcut for a bookmark", &["bookmark this page", "bookmark this", "add this page to my bookmarks", "save this page as a bookmark"]),
    ("Helium", "zoomed in", &["zoom in a little bit more", "zoom in more", "zoom in on the page"]),
    ("Helium", "zoomed out", &["zoom out a tiny bit", "zoom out further"]),
    ("Helium", "reset the zoom", &["reset the zoom", "zoom to 100%", "set the zoom back to 100 percent"]),
    ("Helium", "opened the print dialog", &["print this", "print this out", "print out the page"]),
    ("Helium", "pasted what was copied", &["paste", "paste here", "paste what I just copied"]),
    ("Helium", "opened the app Slack", &["go back to Slack", "switch back to Slack", "take me back to Slack", "return to Slack"]),
    ("Helium", "opened the app Microsoft Word", &["go back to Word", "go back to the Word app"]),
    ("Word", "pressed save", &["save my document", "save the changes", "hit save", "save the presentation"]),
    ("Word", "pressed redo", &["redo", "hit redo"]),
    ("Word", "opened a new document", &["open a new document", "create a blank document", "start a new document"]),
    ("PowerPoint", "went to the next slide", &["go to the next slide", "skip to the next slide", "next slide"]),
    ("PowerPoint", "went to the previous slide", &["go back one slide", "previous slide", "go one slide back"]),
    ("Outlook", "opened a window for a reply to all", &["reply all", "reply to all"]),
    ("Slack", "went to the next channel", &["next channel", "go to the next channel"]),
    ("Spotify", "went to the next song", &["next song", "skip this one", "skip this song", "play the next song", "skip to the next track"]),
    ("Spotify", "pressed play or pause", &["pause this song", "resume the music", "unpause", "continue playing the playlist"]),
    ("Helium", "pressed play or pause", &["resume the video", "unpause the video", "pause this movie", "pause my music"]),
    ("Finder", "made a new folder", &["make a new folder", "create a folder", "add a new folder here"]),
    ("Finder", "opened the app Calculator", &["open the calculator", "start the calculator", "bring up the calculator app"]),
    ("Finder", "opened the app System Settings", &["open the system settings", "open the system preferences"]),
];
#[rustfmt::skip]
const ON_A_MAC: &[Said] = &[
    ("Helium", "opened the history of the browser", &["show me my browser history", "open the browsing history"]),
    ("Helium", "minimised the window", &["minimise this", "minimize the window", "minimise the browser"]),
    ("Helium", "hid the app", &["hide this app", "hide the browser"]),
    ("Helium", "hid the other apps", &["hide everything else", "hide all other apps"]),
    ("Helium", "switched full screen", &["make this window full screen", "make the browser fullscreen"]),
    ("Helium", "quit Spotify", &["quit Spotify", "exit Spotify", "quit the Spotify app"]),
    ("Helium", "opened the folder /Users/ann/Downloads", &["show me my downloads", "open my downloads folder", "take me to the downloads folder"]),
    ("Finder", "opened the folder /Users/ann/Documents", &["show me my documents", "open the documents folder"]),
    ("Finder", "opened the folder /Applications", &["open the applications folder"]),
    ("Finder", "opened the folder /Users/ann/.Trash", &["open the trash", "show me the trash"]),
    ("Finder", "duplicated what is selected", &["duplicate this", "duplicate this file", "duplicate these files", "make a copy of this file"]),
    ("Finder", "opened the info of what is selected", &["get info", "get info on this file"]),
    ("Finder", "went up one folder", &["go up one folder", "go to the parent folder"]),
    ("Finder", "switched to the list view", &["switch to list view", "show as a list"]),
    ("Pages", "switched full screen", &["go to full screen", "make this full screen", "put it in full screen", "exit full screen", "get out of full screen"]),
    ("Pages", "closed the document", &["close the document", "close this file"]),
    ("Pages", "pressed save and closed the document", &["save and close", "save the document and close it", "save and close this document"]),
    ("Pages", "pressed the shortcut for bold", &["make this bold", "bold this", "make the selected text bold"]),
    ("Pages", "pressed the shortcut for italic", &["make this italic", "put this in italics"]),
    ("Pages", "pressed the shortcut for underlined", &["underline this"]),
    ("Notes", "opened a new note", &["make a new note", "open a new note", "start a new note"]),
    ("Mail", "opened a window for a new mail", &["write a new email", "compose a new email", "open a new message"]),
    ("Mail", "opened a window for forwarding the mail", &["forward this", "forward this email"]),
    ("Mail", "had new mail fetched", &["get my new mail", "refresh my inbox"]),
    ("Messages", "opened a new message", &["start a new conversation", "write a new message"]),
    ("Calendar", "opened a new event", &["create a new event", "add a new appointment"]),
    ("Calendar", "went to today in the calendar", &["go to today", "go back to today", "show me today"]),
    ("Calendar", "went to next week in the calendar", &["show me next week", "go to next week"]),
    ("Calendar", "went to next month in the calendar", &["show me next month"]),
    ("Calendar", "switched to the month view", &["switch to month view", "switch to the month view"]),
];

#[test]
fn what_an_app_does_with_a_shortcut_is_known_in_many_words() {
    let mac = if cfg!(target_os = "macos") { ON_A_MAC } else { &[] };
    for (front, what, says) in SHORTCUTS.iter().chain(mac) {
        is_done(front, what, says);
    }
}

#[test]
fn each_app_gets_its_own_keys() {
    let held = |keys: &str| keys.replace("cmd", KEY);
    assert_eq!(keys("Helium", "open a private window"), [held("shift+cmd+n")]);
    assert_eq!(keys("Firefox", "open a private window"), [held("shift+cmd+p")]);
    assert_eq!(keys("Helium", "redo"), [held("shift+cmd+z")]);
    assert_eq!(keys("Microsoft Word", "redo"), [held("cmd+y")]);
    assert_eq!(keys("Spotify", "pause this song"), ["playpause"]);
    assert_eq!(keys("Slack", "next channel"), ["alt+down"]);
    if cfg!(target_os = "macos") {
        assert_eq!(keys("Helium", "go back to the previous page"), ["meta+["]);
        assert_eq!(keys("Calendar", "show me next week"), ["meta+2", "meta+t", "meta+right"]);
    } else {
        assert_eq!(keys("Helium", "go back to the previous page"), ["alt+left"]);
    }
    // The year is a part of the name, and the key goes to the app as the system calls it.
    let save = known(&with("Adobe Photoshop 2026"), "save the project");
    assert_eq!(save.steps[0]["app"], "Adobe Photoshop 2026");
    // It pins a tab, takes the app in front for the browser, or something else plays than what is meant.
    for (front, text) in [
        ("Arc", "bookmark this page"),
        ("Notes", "minimise the browser"),
        ("Notes", "hide the browser"),
        ("Notes", "make the browser full screen"),
        ("Adobe Premiere Pro", "resume the video"),
        ("Helium", "open the calculator"),
        ("Helium", "open the trash"),
        ("Helium", "make it full screen"),
        ("Helium", "make this bold"),
        ("Notes", "new document"),
        ("Notes", "next slide"),
        ("Notes", "next song"),
        ("Notes", "quit Telegram"),
        ("Notes", "go back to Telegram"),
    ] {
        assert_eq!(done(front, text), None, "{text} in {front}");
    }
}

#[test]
fn the_ai_gets_what_follows_if_that_does_not_change_what_came_before() {
    for (front, text, what) in [
        ("Helium", "reload the page and tell me what is new", "reloaded the page ..."),
        ("Finder", "go back to Slack and answer Tom", "opened the app Slack ..."),
        ("Finder", "open YouTube and find the comments", "opened YouTube in a new tab ..."),
        ("Helium", "print this and send it", "opened the print dialog ..."),
    ] {
        assert_eq!(done(front, text).as_deref(), Some(what), "{text}");
    }
}

#[test]
fn an_order_that_can_go_on_waits_for_the_end() {
    let early = |front: &str, text: &str| match super::read(text, false, &with(front)) {
        Reading::Known(known) => known.done,
        Reading::More => "more".into(),
        Reading::Unknown(_) => "no".into(),
    };
    for (front, text) in [
        ("Helium", "reload this"),
        ("Helium", "reopen the tab"),
        ("Helium", "paste"),
        ("Helium", "open an incognito window"),
        ("Helium", "pause the music"),
        ("Helium", "go back to Slack"),
        ("Helium", "open YouTube and"),
        ("Helium", "open YouTube and Gmail"),
        ("Helium", "search cooking videos"),
        ("Notes", "open the calculator"),
        ("Spotify", "skip this"),
        ("PowerPoint", "next slide"),
        ("Finder", "make a new folder"),
        ("Outlook", "reply all"),
    ] {
        assert_eq!(early(front, text), "more", "{text} in {front}");
    }
    assert_eq!(early("Helium", "refresh the page"), "reloaded the page");
    // The AI may begin early with these.
    for text in ["find a good restaurant", "reply to this email", "go back to the drawing board", "make it bold"] {
        assert_eq!(early("Notes", text), "no", "{text}");
    }
}

/// One way to say a phrase of the lists for each of its words.
fn spoken(phrase: &str) -> Vec<String> {
    let parts: Vec<(Vec<&str>, bool)> =
        phrase.split(' ').map(|part| (part.trim_end_matches('?').split('|').collect(), part.ends_with('?'))).collect();
    let most = parts.iter().map(|(words, _)| words.len()).max().unwrap_or(1);
    let say = |i: usize, all: bool| {
        let words = parts.iter().filter(|(_, may_miss)| all || !may_miss).map(|(words, _)| words[i % words.len()]);
        words.collect::<Vec<_>>().join(" ")
    };
    (0..most).flat_map(|i| [say(i, true), say(i, false)]).collect()
}

#[test]
fn every_phrase_of_every_shortcut_is_an_order_alone_and_none_in_a_sentence_about_it() {
    for (phrase, front) in builtin::phrases() {
        for text in spoken(phrase) {
            assert!(done(front, &text).is_some_and(|done| !done.ends_with("...")), "{text:?} in {front}");
            for text in [
                format!("don't {text}"),
                format!("never {text}"),
                format!("I {text}"),
                format!("he said {text}"),
                format!("did you {text}?"),
                format!("how do I {text}"),
                format!("if I {text} it crashes"),
                format!("{text} or not"),
                format!("{text} when I say so"),
                format!("{text}, no, wait"),
                format!("{text} is what he said"),
                format!("tell Tom to {text}"),
            ] {
                assert_eq!(done(front, &text), None, "{text:?} in {front}");
            }
        }
    }
}

#[test]
fn a_site_has_one_name_and_a_name_one_site() {
    let mut names: Vec<&str> = sites::SITES.iter().flat_map(|site| site.names).copied().collect();
    let is_plain = |name: &&str| words::plain(name).join(" ") == **name;
    assert!(names.iter().all(is_plain), "nobody could say it");
    let count = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), count);
    for site in sites::SITES {
        let is_open_ended =
            site.search.is_none_or(|search| search.starts_with("https://") && search.ends_with(['=', '/']));
        assert!(site.url.starts_with("https://") && is_open_ended, "{}", site.shown);
    }
}

/// Talk among friends, questions, wishes that need thought or a look at the screen, and names that sound like something else.
#[rustfmt::skip]
const LEFT_TO_THE_AI: &[&str] = &[
    "let's go back to that restaurant", "go back to work", "go back to sleep", "go back to school",
    "let's go back to what we said about Excel", "go back to where we were", "go back to the first version", "go back to the old design",
    "go back to the word I said before", "take me back to the hotel", "back to square one", "back to business", "back to you",
    "return to sender", "I went back to Slack yesterday", "we should go back to Slack", "don't go back to Slack",
    "go back to Slack or Teams", "go back to Slack when you are done", "quit your job", "quit it", "quit smoking", "quit talking",
    "I quit Spotify last year", "should I quit Spotify", "don't quit Spotify", "quit Spotify when the song is over", "quit Spotify Premium",
    "quit school", "quit everything", "exit the building", "exit through the back", "exit this", "quit word games", "close Spotify",
    "close Chrome", "close the browser", "close this", "close it", "close the tab with the recipe", "close this chapter", "close the deal",
    "close my eyes", "close this window behind you", "the window is closed", "open the window", "open the calculator app store page",
    "open a calculator company", "is the calculator open", "skip this part", "skip this step", "skip this meeting",
    "skip this one and do the next", "skip the intro", "skip the ad", "skip the song and dance", "skip breakfast", "skip the first two",
    "the next song is my favourite", "next song is great", "what's the next song", "next one", "next please", "next week",
    "next month is better", "next time", "next slide shows the numbers", "on the next slide you see the numbers", "the next slide",
    "the next slide is about money", "the previous slide was better", "make a slide", "make a new slide about sales", "delete this slide",
    "next channel is better", "which channel is next", "show me next week's numbers", "show me next week's meetings",
    "show me this month's sales", "show me what's on today", "show me today's news", "show me today's meetings",
    "show me tomorrow's weather", "show me tomorrow if it rains", "what's next week", "go to next week's meeting", "see you next week",
    "go to today's page", "day view is better", "new event for Friday", "new event with Tom on Monday", "new event at noon",
    "a new event has come up", "new note to self", "new note about the party", "new note, buy milk", "make a new note about the garden",
    "take a note", "make a note of that", "write a note", "write a new note to Anna", "new email from Tom", "new email for Anna",
    "new message from Tom", "write a new email to Tom", "write me a new email", "write an email",
    "write a new message to Tom that I am late", "new messages", "new mail has come", "any new mail", "get new mail from Tom",
    "get the mail", "get my mail from the post office", "check my mail", "check for new mail", "refresh my memory of the mail",
    "new document about cats", "make me a new document", "make a new presentation about sales", "make me a new presentation",
    "create a presentation", "make a presentation", "new presentation for Monday", "create a new spreadsheet with my expenses",
    "make a new folder called Bills", "make a new folder for the bills", "new folder please and call it Bills",
    "create a folder structure for the project", "make a folder for each client", "add a folder to the project",
    "create a folder in my documents", "new reminder to call mum", "new reminder for tomorrow", "reply to this email", "reply to this",
    "reply to Tom", "reply all and say thanks", "reply all is a bad idea", "reply to all of them", "reply to all the comments",
    "reply to everyone", "don't reply all", "forward this to Tom", "forward this to Anna and Tom", "forward this mail to my boss",
    "fast forward", "fast forward this", "look forward to this", "duplicate content is bad", "duplicate this layer",
    "duplicate this slide five times", "make a copy of this key", "make a copy", "get info about flights", "get info on Tom",
    "get the information about this company", "get info from Anna", "go up a hill", "go up a bit", "go up one floor",
    "show as many as you can", "show as list items", "list view or grid view", "hide this from Tom", "hide the body", "hide everything",
    "hide the comments", "hide this", "hide the application form", "minimise this cost", "minimise the window of time",
    "minimize the damage", "full screen is better", "is this full screen", "make this fullscreen when I click",
    "full screen mode does not work", "exit full screen is broken", "leave the full screen alone", "print this in colour",
    "print this page in black and white", "print out the invoices", "print two copies", "print hello world", "paste it", "paste that",
    "paste it here", "paste the link", "paste the text from the mail", "paste the clipboard into Word", "tooth paste", "copy and paste",
    "copy and paste this", "paste what Tom sent", "paste what I copied yesterday", "paste here what I said", "redo it", "redo that",
    "redo the design", "redo this", "redo the kitchen", "redo the whole thing", "redo my hair", "bold move", "make it bold",
    "make this bold and red", "make this bolder", "make this text shorter", "make this bold statement", "bold this and underline that",
    "make the title bold", "underline this point in the talk", "underline this word", "save that", "save the date", "save the world",
    "save the file as report", "save the document as a PDF", "save the document to my desktop", "save the project under another name",
    "save my document before you go on", "save my changes to the server", "save the planet", "save this page", "save money",
    "don't save the document", "did you save the document", "save the file when you are done", "bookmark this for later",
    "book mark a table", "add this page to my reading list", "add this to my favourites playlist", "save this page to my notes",
    "show me my history teacher", "open the history book", "show me the history of Rome", "show my history", "browser history is long",
    "reset the password", "reset the page", "reset zoom meeting", "reset the zoom meeting link", "zoom in on the logo",
    "zoom in on the second picture", "zoom in on what he said", "zoom out and look at the big picture", "zoom meeting", "start zoom",
    "make the page better", "make the page faster", "make the page blue", "make the page bigger than the other",
    "make this page smaller in file size", "make the website bigger", "reload the data", "reload it with the new code",
    "reload this when it is done", "reload the page every five minutes", "refresh the design", "refresh the token", "refresh this list",
    "reopen the ticket", "reopen the case", "reopen the shop", "reopen the tab with the recipe", "restore the backup", "restore the file",
    "restore the tab bar", "bring back the old days", "bring back the tab with my notes", "bring the tab back to the first place",
    "open the tab I had yesterday", "open the last tab", "open the previous tab", "undo closing the deal", "open a private message",
    "open a private window seat", "open an incognito window and go to example.com", "in incognito, search for shoes", "new private message",
    "go private", "private mode for my phone", "open private browsing settings", "new tab with my notes", "open a new tab with my calendar",
    "open a new tab for the recipe", "open a new tab for each link", "open a new tab to check the weather", "open another tab for that",
    "make a new window for the kitchen", "fresh window of opportunity", "open a new tab in Excel", "pause for a second", "pause it there",
    "pause this", "pause this campaign", "pause the campaign", "pause the conversation", "pause the video at two minutes",
    "pause the music when Tom calls", "pause the video editing", "pause the show", "stop it", "stop the video", "stop the car",
    "stop the music video", "stop the music at ten", "stop the recording", "stop playing around", "my resume", "resume the download",
    "resume the task", "resume work", "resume where we left off", "continue playing", "continue the video", "play some music",
    "play the next video", "play the next song Tom likes", "play that funky music", "play the music louder", "play jazz",
    "play the song again", "turn the music down", "turn the music up", "turn off the music at ten", "turn off the music in the kitchen",
    "turn off the lights", "turn it off", "turn it up", "press play when I say so", "hit refresh when it is done", "find Tom on Facebook",
    "find my orders on Amazon", "find comments on YouTube", "find a good restaurant on Google Maps", "find good tutorials on YouTube",
    "find me a good tutorial on YouTube", "find me on YouTube", "find people on LinkedIn", "find leads on Google Maps",
    "find influencers on YouTube", "find it on YouTube", "find that song on YouTube", "find him on YouTube",
    "find 10 videos about cats on YouTube", "find two restaurants on Google Maps", "find my channel on YouTube",
    "find unread emails in Gmail", "find invoices in Gmail", "find bugs on GitHub", "find files in Google Drive",
    "find new videos on YouTube", "find the latest video on YouTube", "find something on YouTube", "find out what is popular on YouTube",
    "find the name of the song on YouTube", "find cheap flights online", "find cats on the web", "find cats on the internet",
    "find help on Google", "look for my keys on the table", "look for it on Google", "look for the settings on YouTube",
    "look for Tom on the list", "look for trouble", "look for a job", "look on YouTube", "search me on Google",
    "search the comments on YouTube", "search my videos on YouTube", "search my name on Google", "search this on Google",
    "search that on YouTube", "search something on YouTube", "search history on YouTube", "search results on Google are bad",
    "search messages on WhatsApp", "search my mail", "search party on the mountain", "find the word that means happy",
    "find the words to say it", "find the word for it", "find the word I was looking for", "find the right word",
    "find the text that Tom wrote", "find the text on the screen", "the word is budget", "ask Google for help", "ask Google to help",
    "ask Google", "ask Google what that means", "ask Google about it", "ask Google, he knows", "I asked Google how to boil an egg",
    "ask Google maps", "ask Tom how to boil an egg", "ask Google if it is true", "go to discord with them", "the discord between them",
    "open discord between friends", "Gemini is my star sign", "I am a Gemini", "show me the way to Amazon", "let's go to Ikea",
    "let's go to the cinema", "let's go to Walmart", "open the Asana task about the party", "yahoo, we did it", "head to the airport",
    "head over to Tom", "head to bed", "jump to conclusions", "jump to the end", "jump to the second part", "load the dishwasher",
    "load the file", "load up the car", "fire up the grill", "go over to Tom", "go over the plan", "go onto the roof",
    "show me my downloads speed", "show me my documents from last week", "show me my documents about cats", "show me the documents",
    "show me my desktop", "show me my pictures", "show me my music", "open my pictures", "open my music", "open the documents",
    "open my documents from Tom", "open the downloads page", "open the music", "open the music video",
    "open the applications of these students", "open the pictures of the party", "open the trash bag", "take out the trash", "trash this",
    "the trash is full", "empty the trash", "put it in the trash", "delete it from the trash", "open the trash and empty it",
    "is there something in the trash", "can you hear me", "can you open it", "can you close it", "can we go", "could we do that later",
    "can we open YouTube or is it blocked", "oh no", "oh well", "go ahead", "go and see", "go ahead and do it", "go and get some milk",
    "open, um, the thing", "um, never mind", "uh, don't open YouTube", "open YouTube, um, no", "search the web for, um, that thing",
    "google um you know what I mean", "open YouTube if Tom says yes", "open YouTube if you want me to be happy",
    "open YouTube if you can find the video", "open YouTube would you say it is good", "open YouTube on my phone", "open YouTube on the TV",
    "open YouTube on my computer at work", "save the document if you think it is good", "close the document that Tom sent",
    "close this file cabinet", "close the project", "could you maybe reload the page", "I think you should reload the page",
    "you can reload the page", "Tom, reload the page", "tell Tom to reload the page", "he said reload the page",
    "if you reload the page it works", "when I reload the page it is gone", "the page needs a reload", "why does it reload the page",
    "did you reload the page", "have you reloaded the page?", "reload the page or not", "reload the page instead", "reload the page later",
    "reload the page, no, wait", "not the page, the tab", "no, go back to Slack", "Open YouTube. Slack is down.",
    "open YouTube and Slack me the link", "open YouTube and Gmail me the link", "open YouTube and Reddit people will love it",
    "open YouTube and word it better", "open YouTube uh Gmail", "open YouTube, not Gmail", "open YouTube and not Gmail",
    "open YouTube and my notes", "open YouTube and Tom's page", "open YouTube and Facebook messages", "YouTube and Gmail",
    "the difference between YouTube and Twitch", "do a lot of people use YouTube", "do a good job", "do a Google search for that",
    "save it and close it tomorrow", "find videos on YouTube", "find my videos on YouTube", "search videos on YouTube",
    "make the page bigger", "make the website smaller", "open Etsy orders", "open Discord server settings", "search channel on YouTube",
    "search for it on YouTube and Google", "open the second result", "find me a nicer laptop than this one", "click on the blue button",
    "what does this page say about refunds", "close all the tabs I don't need", "open that article from yesterday", "log me in",
    "reply to Anna and tell her I'm coming", "write an email to the landlord about the heating", "did Peter write back",
    "delete this email", "send it", "find the invoice from last month", "unsubscribe me from this", "open the last one from the bank",
    "mark them all as read except the ones from work", "delete these files", "move this to the folder with the invoices",
    "rename all of these to something sensible", "open the thing I was working on this morning", "what's in this folder",
    "play something relaxing", "what song is this", "add this to my running playlist", "go to the part where he talks about money",
    "put this on the left and the notes on the right", "close everything except the browser", "open the other one", "restart the computer",
    "why is my computer so slow", "it's a bit cold in here", "make it nicer", "make this paragraph shorter", "fix the spelling",
    "delete the last sentence", "write a short letter to my boss", "what did I write about the budget", "don't save it",
    "tell Maria I'll be late", "what did Tom say", "answer him", "yeah I told him to open the door", "let's close this topic and go home",
    "hey did you see that video", "leave the meeting", "what do I have tomorrow", "move my three o'clock to four",
    "add lunch with Sam on Friday at one", "cancel the meeting with Jo", "am I free on Monday", "search for cheap flights to Lisbon",
    "hey can you look up the weather in Oslo", "make the text bigger", "open my email", "can you check for new mail",
    "put on some jazz on YouTube", "can you close chrome", "hide this window", "undo that", "make it italic", "mute my microphone",
    "open my calendar", "stop the music", "turn off the music", "reply", "forward", "next", "skip", "bold", "hide", "exit", "a slide",
    "one slide", "resume", "continue", "search cats", "find cats", "look for cats", "search the page", "minimise the browser war",
    "go back to Tom", "open the terminal in the editor", "quit Chrome",
    "empty folder", "empty document", "ask Google nicely", "ask Google Assistant", "ask Tom on YouTube", "incognito", "private",
    "open private", "go private with this", "new private chat", "quit the app", "quit this app", "quit Netflix", "open the app",
    "start a new life", "start a new game", "add a new page", "create a new project", "create a new branch", "new page", "new project",
    "print the last page", "print the tickets", "paste the picture", "redo the last slide", "make this italic text normal",
    "underline this sentence", "show it as a list", "hide the sidebar", "hide the other tabs", "minimise all windows",
    "full screen the video", "put the video in full screen", "make the window bigger", "next episode", "next video", "next chapter",
    "skip to the end", "skip to the next chapter", "skip this ad", "previous song", "go to the next page", "next page", "previous page",
    "next message", "next email", "today", "this week", "next month", "show me next Tuesday", "show me the week in review", "save my place",
    "save the file as a copy", "reopen the document", "reopen the window", "bring back the last version", "bookmark that",
    "remember this page", "open my browser", "open the browser", "zoom to 200 percent", "zoom to fit", "reset my settings",
    "search it on YouTube", "search the latest news on YouTube", "find somebody on YouTube", "find us on YouTube",
    "find cats on my computer", "look for our video on YouTube", "look for more on Google", "look at cats on YouTube",
    "open YouTube and Tom", "load the page again", "head to the store", "can I open YouTube", "I want to open YouTube",
    "I need to open YouTube", "let me open YouTube", "maybe open YouTube", "Tom open YouTube", "open YouTube after this song",
    "open YouTube in five minutes", "open YouTube tomorrow", "open YouTube on the second screen", "open YouTube with the sound off",
    "pause Spotify", "pause my subscription", "resume the meeting", "resume the video call", "resume playing chess", "duplicate this tab",
    "create a folder on the desktop called Tests", "a folder", "refresh my mail password", "update my email address",
    "update my mail settings", "reply to all of it", "write a new email about the meeting", "open a new email account",
    "create a new email template", "compose a new song", "compose a new message for Tom", "start a new chat with Tom",
    "create a new event page", "create a new spreadsheet for the budget",
];

#[test]
fn what_is_not_certain_is_left_to_the_ai_in_every_app() {
    let fronts =
        ["Helium", "Finder", "Mail", "Microsoft Word", "Spotify", "Calendar", "Slack", "Microsoft PowerPoint", "Notes"];
    for (i, text) in LEFT_TO_THE_AI.iter().enumerate() {
        for (k, front) in fronts.iter().enumerate() {
            // As it is said and with some politeness around it.
            let text = if (i + k) % 2 == 0 { text.to_string() } else { format!("Okay, {text}, please.") };
            assert_eq!(done(front, &text), None, "{text:?} in {front}");
        }
    }
}
