//! The apps that are installed on a Linux computer, by the files that its menus are made of.

/// One app, as its file describes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    /// The name of its file without the ending, which is also how the app calls itself.
    pub id: String,
    /// Its name, and that in the language of the person.
    pub names: Vec<String>,
    /// The command that starts it, as it is written there.
    pub exec: String,
    pub path: Option<String>,
    /// The class that its windows have.
    pub class: Option<String>,
    pub in_terminal: bool,
    /// The kinds of files that it opens.
    pub opens: Vec<String>,
    /// Programs open documents with it, but no menu shows it.
    pub is_hidden: bool,
}

/// Read the file of an app. `languages` are those of the person, the best one first, such as "de_DE" and "de".
pub fn read(id: &str, text: &str, languages: &[String]) -> Option<Entry> {
    let mut entry = Entry { id: id.into(), ..Entry::default() };
    let (mut inside, mut is_app, mut name, mut local) = (false, false, None, None::<(usize, String)>);
    for line in text.lines().map(str::trim).filter(|line| !line.starts_with('#')) {
        if line.starts_with('[') {
            // The other parts are for single commands, such as a new window.
            inside = line == "[Desktop Entry]";
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| inside) else { continue };
        let (key, value) = (key.trim(), plain(value.trim()));
        let yes = value == "true";
        match key {
            "Type" => is_app = value == "Application",
            "Name" => name = Some(value),
            "Exec" => entry.exec = value,
            "Path" if !value.is_empty() => entry.path = Some(value),
            "StartupWMClass" if !value.is_empty() => entry.class = Some(value),
            "MimeType" => entry.opens = value.split(';').filter(|k| !k.is_empty()).map(str::to_string).collect(),
            "Terminal" => entry.in_terminal = yes,
            "NoDisplay" => entry.is_hidden = yes,
            // One that was taken away by the person or by a later system.
            "Hidden" if yes => return None,
            _ => {
                let language = key.strip_prefix("Name[").and_then(|key| key.strip_suffix(']'));
                let rank = language.and_then(|language| languages.iter().position(|known| known == language));
                if let Some(rank) = rank.filter(|rank| local.as_ref().is_none_or(|(best, _)| rank < best)) {
                    local = Some((rank, value));
                }
            }
        }
    }
    entry.names = [local.map(|(_, name)| name), name].into_iter().flatten().filter(|name| !name.is_empty()).collect();
    entry.names.dedup();
    (is_app && !entry.names.is_empty() && !entry.exec.is_empty()).then_some(entry)
}

/// A text as it is meant, where some letters are written with a backslash.
fn plain(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut letters = value.chars();
    while let Some(c) = letters.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match letters.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            // It means something to the command, not here.
            Some(other) => out.extend(['\\', other]),
            None => out.push('\\'),
        }
    }
    out
}

impl Entry {
    /// Whether somebody means this app by `name`.
    pub fn is(&self, name: &str) -> bool {
        let name = name.trim().to_lowercase();
        let same = |known: &str| known.trim().to_lowercase() == name;
        // The last part of a name such as org.xfce.mousepad is what people call it.
        let short = self.id.rsplit('.').next().unwrap_or(&self.id);
        !name.is_empty()
            && (self.names.iter().any(|known| same(known))
                || same(&self.id)
                || same(short)
                || self.class.as_deref().is_some_and(same))
    }

    /// Whether a window with these two names in its class belongs to this app, and how surely: the least is the surest.
    pub fn owns(&self, class: &(String, String)) -> Option<u8> {
        let same = |known: &str| [&class.0, &class.1].into_iter().any(|name| name.eq_ignore_ascii_case(known));
        match &self.class {
            Some(class) => same(class).then_some(0),
            None if same(&self.id) => Some(1),
            None if self.id.rsplit('.').next().is_some_and(same) => Some(2),
            // Many files can start one program, each for another purpose.
            None => self.program().is_some_and(|program| same(&program)).then_some(3),
        }
    }

    /// The name of the program that it starts, without its folder.
    pub fn program(&self) -> Option<String> {
        let words = words(&self.exec)?;
        // Some set a variable first.
        let first = words.iter().find(|word| *word != "env" && !word.contains('='))?;
        Some(first.rsplit('/').next().unwrap_or(first).to_string())
    }

    /// The program to start and what it is given. `file` is what it is to open.
    pub fn command(&self, file: Option<&str>) -> Option<Vec<String>> {
        let mut out = Vec::new();
        let mut placed = false;
        for word in words(&self.exec)? {
            match word.as_str() {
                "%f" | "%F" | "%u" | "%U" => {
                    placed = true;
                    out.extend(file.map(str::to_string));
                }
                // Its picture, and things that nobody uses any more.
                "%i" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m" => {}
                "%c" => out.extend(self.names.first().cloned()),
                "%k" => {}
                word => {
                    let place = |code: &str| word.contains(code);
                    placed |= ["%f", "%F", "%u", "%U"].into_iter().any(place) && file.is_some();
                    let mut word = word.replace("%%", "\0");
                    for code in ["%f", "%F", "%u", "%U"] {
                        word = word.replace(code, file.unwrap_or_default());
                    }
                    out.push(word.replace('\0', "%"));
                }
            }
        }
        // One that says nothing of files gets it at the end, as a person would write it.
        if !placed {
            out.extend(file.map(str::to_string));
        }
        (!out.is_empty()).then_some(out)
    }
}

/// The app that a window belongs to.
pub fn of_window<'a>(all: &'a [Entry], class: &(String, String)) -> Option<&'a Entry> {
    let sure = all.iter().filter_map(|entry| Some((entry.owns(class)?, entry.is_hidden, entry)));
    sure.min_by_key(|(rank, is_hidden, _)| (*rank, *is_hidden)).map(|(.., entry)| entry)
}

/// An app that says that it opens this kind of file, for a person who has chosen none.
pub fn for_kind<'a>(all: &'a [Entry], kind: &str) -> Option<&'a Entry> {
    all.iter().find(|entry| !entry.is_hidden && !entry.in_terminal && entry.opens.iter().any(|known| known == kind))
}

/// The kind of a file by its name, from the list of the system, whose lines are such as "50:text/plain:*.txt". The number
/// says how sure it is.
pub fn kind_of(name: &str, list: &str) -> Option<String> {
    let lower = name.to_lowercase();
    let fits = |pattern: &str| match pattern.strip_prefix('*') {
        Some(end) => lower.ends_with(&end.to_lowercase()),
        None => lower == pattern.to_lowercase(),
    };
    let known = list.lines().filter(|line| !line.starts_with('#')).filter_map(|line| {
        let mut parts = line.splitn(3, ':');
        let (sure, kind, pattern) = (parts.next()?.parse::<u32>().ok()?, parts.next()?, parts.next()?);
        // Flags can follow, such as for names that are written in capitals only.
        let pattern = pattern.split(':').next().unwrap_or(pattern);
        // The longest one says the most: ".tar.gz" before ".gz".
        fits(pattern).then_some(((sure, pattern.len()), kind))
    });
    known.max_by_key(|(rank, _)| *rank).map(|(_, kind)| kind.to_string())
}

/// A kind and those that it is a sort of, the closest first: every script is also a text.
pub fn wider(kind: &str, list: &str) -> Vec<String> {
    let mut all = vec![kind.to_string()];
    let mut next = 0;
    while let Some(this) = all.get(next).cloned() {
        let above = list.lines().filter_map(|line| line.split_once(' ')).filter(|(known, _)| *known == this);
        for (_, kind) in above {
            if !all.iter().any(|known| known == kind) {
                all.push(kind.trim().to_string());
            }
        }
        next += 1;
    }
    if kind.starts_with("text/") && !all.iter().any(|known| known == "text/plain") {
        all.push("text/plain".into());
    }
    all
}

/// The app that a person has chosen for a kind of file, from the file in which their choices are kept.
pub fn chosen(kind: &str, list: &str) -> Option<String> {
    let mut inside = false;
    for line in list.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[Default Applications]";
        } else if inside
            && let Some((known, apps)) = line.split_once('=')
            && known.trim() == kind
        {
            let first = apps.split(';').map(str::trim).find(|id| !id.is_empty())?;
            return Some(first.trim_end_matches(".desktop").to_string());
        }
    }
    None
}

/// The words of a command. No shell reads it, so nothing in it can be a command of its own.
fn words(exec: &str) -> Option<Vec<String>> {
    let (mut all, mut word) = (Vec::new(), None::<String>);
    let (mut quoted, mut letters) = (false, exec.chars());
    while let Some(c) = letters.next() {
        match c {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            '\\' if quoted => word.get_or_insert_default().push(letters.next()?),
            c if c.is_whitespace() && !quoted => all.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    all.extend(word);
    (!quoted).then_some(all)
}

/// The languages of the person, from the variables that say so, such as "de_DE.UTF-8".
pub fn languages(set: &str) -> Vec<String> {
    let mut out = Vec::new();
    for one in set.split(':').filter(|one| !one.is_empty() && !["C", "POSIX"].contains(one)) {
        let whole = one.split(['.', '@']).next().unwrap_or(one);
        out.push(whole.to_string());
        out.extend(whole.split_once('_').map(|(language, _)| language.to_string()));
    }
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOUSEPAD: &str = "[Desktop Entry]\nVersion=1.0\nName=Mousepad\nName[de]=Schreibblock\nName[de_AT]=Zettel\n\
        Comment=Simple Text Editor\nExec=mousepad %U\nTerminal=false\nType=Application\nStartupNotify=true\n\
        [Desktop Action preferences]\nName=Text Editor Settings\nExec=mousepad --preferences\n";

    fn entry(exec: &str) -> Entry {
        Entry { id: "org.xfce.mousepad".into(), names: vec!["Mousepad".into()], exec: exec.into(), ..Entry::default() }
    }

    #[test]
    fn an_app_is_known_by_its_name_in_either_language_and_by_that_of_its_file() {
        let here = read("org.xfce.mousepad", MOUSEPAD, &languages("de_DE.UTF-8")).unwrap();
        assert_eq!(
            (here.names.as_slice(), here.exec.as_str()),
            (["Schreibblock".into(), "Mousepad".into()].as_slice(), "mousepad %U")
        );
        for name in ["schreibblock", " Mousepad ", "org.xfce.mousepad"] {
            assert!(here.is(name), "{name}");
        }
        assert!(!here.is("Text Editor Settings") && !here.is("Zettel") && !here.is(""));
        assert_eq!(here.owns(&("mousepad".into(), "Mousepad".into())), Some(2));
        assert_eq!(here.owns(&("thunar".into(), "Thunar".into())), None);
    }

    #[test]
    fn a_window_belongs_to_the_app_and_not_to_a_tool_that_starts_the_same_program() {
        let thunar = |id: &str, name: &str, exec: &str, opens: &[&str]| Entry {
            id: id.into(),
            names: vec![name.into()],
            exec: exec.into(),
            opens: opens.iter().map(|kind| kind.to_string()).collect(),
            ..Entry::default()
        };
        let all = [
            thunar("thunar-bulk-rename", "Bulk Rename", "thunar --bulk-rename %F", &[]),
            thunar("thunar-settings", "File Manager Settings", "thunar-settings", &[]),
            thunar("thunar", "Thunar File Manager", "thunar %U", &["inode/directory"]),
        ];
        let class = ("thunar".into(), "Thunar".into());
        assert_eq!(of_window(&all, &class).unwrap().id, "thunar");
        assert_eq!(of_window(&all, &("other".into(), "Other".into())), None);
        assert_eq!(for_kind(&all, "inode/directory").unwrap().id, "thunar");
        assert!(for_kind(&all, "text/plain").is_none());
    }

    #[test]
    fn what_is_no_app_or_was_taken_away_is_left_out() {
        assert!(read("a", &MOUSEPAD.replace("Type=Application", "Type=Link"), &[]).is_none());
        assert!(read("a", &MOUSEPAD.replace("Version=1.0", "Hidden=true"), &[]).is_none());
        assert!(read("a", "", &[]).is_none());
        assert!(read("a", &MOUSEPAD.replace("Version=1.0", "NoDisplay=true"), &[]).unwrap().is_hidden);
    }

    #[test]
    fn a_file_is_put_where_the_app_wants_it_and_is_one_word_whatever_is_in_it() {
        let nasty = "/tmp/a b; rm -rf $HOME \"x\"";
        let given = |exec: &str, file| entry(exec).command(file).unwrap();
        assert_eq!(given("mousepad %U", Some(nasty)), ["mousepad", nasty]);
        assert_eq!(given("mousepad %U", None), ["mousepad"]);
        assert_eq!(
            given("env A=b \"/opt/my app/run\" --file=%f --is 100%%", Some("/x")),
            ["env", "A=b", "/opt/my app/run", "--file=/x", "--is", "100%"]
        );
        assert_eq!(given("viewer %i %c", Some("/x")), ["viewer", "Mousepad", "/x"]);
        assert_eq!(entry("broken \"quote").command(None), None);
        assert_eq!(entry("env A=b /opt/x/run --y").program().as_deref(), Some("run"));
    }

    #[test]
    fn the_kind_of_a_file_is_told_by_its_name_and_leads_to_the_app_that_was_chosen() {
        let names = "# made by a program\n50:text/plain:*.txt\n10:text/x-todo-txt:todo.txt\n50:application/gzip:*.gz\n\
                     50:application/x-compressed-tar:*.tar.gz\n60:text/x-python:*.py\n50:text/x-python3:*.py\n50:image/x-raw:*.C:cs\n";
        let kind = |name| kind_of(name, names);
        assert_eq!(kind("Paper.TXT").as_deref(), Some("text/plain"));
        assert_eq!(kind("a.tar.gz").as_deref(), Some("application/x-compressed-tar"));
        assert_eq!((kind("a.py").as_deref(), kind("nothing")), (Some("text/x-python"), None));
        let sorts = "text/x-python application/x-executable\ntext/x-python text/plain\nimage/svg+xml application/xml\n";
        assert_eq!(wider("text/x-python", sorts), ["text/x-python", "application/x-executable", "text/plain"]);
        assert_eq!(wider("text/markdown", sorts), ["text/markdown", "text/plain"]);
        let choices = "[Added Associations]\ntext/plain=wrong.desktop;\n[Default Applications]\ntext/plain=org.xfce.mousepad.desktop;vim.desktop;\n";
        assert_eq!(chosen("text/plain", choices).as_deref(), Some("org.xfce.mousepad"));
        assert_eq!(chosen("text/html", choices), None);
    }

    #[test]
    fn the_languages_of_the_person_are_tried_from_the_best_one_on() {
        assert_eq!(languages("de_AT.UTF-8:en_GB"), ["de_AT", "de", "en_GB", "en"]);
        assert!(languages("C").is_empty() && languages("").is_empty());
        let local = read("a", MOUSEPAD, &languages("de_AT")).unwrap();
        assert_eq!(local.names[0], "Zettel");
    }
}
