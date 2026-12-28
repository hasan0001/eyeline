import Foundation

/// How the person's own words were carried out before, so that the same words work at once the next time, without the AI. It
/// learns only from what the AI has clicked or pressed for them, and forgets it with the first word against it.
@MainActor final class Habits {
    /// Something that is clicked, or a shortcut.
    struct Step: Codable, Equatable {
        var role: String?, label: String?
        var key: String?, held: [String]?
    }

    struct Habit: Codable, Equatable {
        /// What was said, without politeness. A name keeps its capital letter.
        var words: [String]
        var app: String
        var steps: [Step]
        /// It has been right twice, or the words name the thing. Before that it only waits to be seen again.
        var sure: Bool
    }

    /// Learnt or used a moment ago: the person can still say that it was wrong.
    private struct Fresh {
        var habit: Habit
        var isUsed: Bool
        /// The sentence it belongs to, which says nothing against it.
        weak var sentence: AnyObject?
        var until: ContinuousClock.Instant
        var sentencesLeft = 2
    }

    /// Those that were used last are at the end.
    private(set) var all: [Habit] = []
    private var fresh: [Fresh] = []
    private let file: URL?
    private let correctable: Duration
    private let most: Int

    /// Without a file it remembers until the program ends.
    init(file: URL? = nil, correctable: Duration = .seconds(30), most: Int = 500) {
        (self.file, self.correctable, self.most) = (file, correctable, most)
        if let file, let data = try? Data(contentsOf: file), let known = try? JSONDecoder().decode([Habit].self, from: data) { all = known }
    }

    // MARK: Using it

    /// What these words did before, in whichever app.
    func known(_ text: String) -> [Habit] {
        guard let said = Self.phrase(text) else { return [] }
        return all.filter { $0.sure && Self.isSame($0.words, said) }
    }

    /// Something longer that begins like this did something too: "Open the bills" and "open the bills from May".
    func canGoOn(_ text: String) -> Bool {
        guard let said = Self.phrase(text) else { return false }
        return all.contains { $0.words.count > said.count && Self.isSame(Array($0.words.prefix(said.count)), said) }
    }

    /// The one thing with this role and label, when it can be used.
    static func thing(for step: Step, in things: Things) -> Thing? {
        let same = things.elements.filter { $0.role == step.role && $0.label == step.label }
        return same.count == 1 && same[0].enabled && !things.isPartial ? same[0] : nil
    }

    func used(_ habit: Habit, by sentence: AnyObject) {
        if let at = all.firstIndex(of: habit) { all.append(all.remove(at: at)) }
        save()
        watch(Fresh(habit: habit, isUsed: true, sentence: sentence, until: .now + correctable))
    }

    // MARK: Learning it

    /// The AI has finished, and did this for the sentence.
    func learn(_ text: String, _ did: [Handled], by sentence: AnyObject) {
        settle()
        guard let habit = Self.habit(text, did) else { return }
        // Other words for the same thing so soon: one of the two was not what they wanted.
        let isOther = { (old: Fresh) in !Self.isSame(old.habit.words, habit.words) && old.habit.app == habit.app && old.habit.steps.contains(where: habit.steps.contains) }
        fresh.filter { isOther($0) && $0.isUsed }.forEach { forget($0.habit) }
        fresh.removeAll(where: isOther)
        if let at = fresh.firstIndex(where: { !$0.isUsed && $0.habit.app == habit.app && Self.isSame($0.habit.words, habit.words) }) {
            // The same words again. Twice the same is right, and something else means that the first was not.
            if fresh.remove(at: at).habit.steps == habit.steps { keep(habit) }
        }
        watch(Fresh(habit: habit, isUsed: false, sentence: sentence, until: .now + correctable))
    }

    /// Everything that is said for Eyeline, once it is over. True when it speaks against what was just done.
    @discardableResult func hear(_ text: String, _ sentence: AnyObject?) -> Bool {
        settle()
        guard Self.against.isDisjoint(with: Likeness.plain(text)) else {
            correct(but: sentence)
            return true
        }
        for at in fresh.indices where fresh[at].sentence == nil || fresh[at].sentence !== sentence { fresh[at].sentencesLeft -= 1 }
        settle()
        return false
    }

    /// What was just done was not what they wanted.
    func correct(but sentence: AnyObject? = nil) {
        let wrong = fresh.filter { $0.sentence == nil || $0.sentence !== sentence }
        fresh.removeAll { old in wrong.contains { $0.habit == old.habit } }
        wrong.filter(\.isUsed).forEach { forget($0.habit) }
    }

    func forget(_ habit: Habit) {
        fresh.removeAll { $0.habit == habit }
        guard let at = all.firstIndex(of: habit) else { return }
        all.remove(at: at)
        save()
    }

    func forgetAll() {
        (all, fresh) = ([], [])
        save()
    }

    private func watch(_ new: Fresh) {
        fresh.append(new)
        Task { [weak self] in
            try? await Task.sleep(until: new.until)
            self?.settle()
        }
    }

    /// Nobody has said anything against these in time.
    private func settle() {
        let over = fresh.filter { $0.until <= .now || $0.sentencesLeft <= 0 }
        fresh.removeAll { $0.until <= .now || $0.sentencesLeft <= 0 }
        over.filter { !$0.isUsed }.forEach { keep($0.habit) }
    }

    private func keep(_ habit: Habit) {
        var habit = habit
        if let at = all.firstIndex(where: { $0.app == habit.app && Self.isSame($0.words, habit.words) }) {
            if all.remove(at: at).steps == habit.steps { habit.sure = true }
        }
        all.append(habit)
        all.removeFirst(max(0, all.count - most))
        save()
    }

    /// For the person's own eyes only, also while it is being written.
    private func save() {
        guard let file, let data = try? JSONEncoder().encode(all) else { return }
        let new = file.appendingPathExtension("new")
        try? FileManager.default.removeItem(at: new)
        let opened = open(new.path, O_WRONLY | O_CREAT | O_EXCL, 0o600)
        guard opened >= 0 else { return }
        let handle = FileHandle(fileDescriptor: opened, closeOnDealloc: true)
        guard (try? handle.write(contentsOf: data)) != nil, rename(new.path, file.path) == 0 else {
            try? FileManager.default.removeItem(at: new)
            return
        }
    }

    // MARK: What can be learnt

    static func habit(_ text: String, _ did: [Handled]) -> Habit? {
        guard let words = phrase(text), (1...2).contains(did.count), let app = did.first?.app, !app.isEmpty,
            did.allSatisfy({ $0.app == app && $0.worked }), !isVault(app)
        else { return nil }
        let steps = did.compactMap { one -> Step? in
            if one.doing == "key", let key = one.key?.lowercased(), isShortcut(key, one.modifiers ?? []) { return Step(key: key, held: one.modifiers ?? []) }
            guard one.doing == "click", let role = one.role, let label = one.label, !label.isEmpty, label.count <= 200, !Risky.isRisky(label),
                Reflexes.secrets.isDisjoint(with: Likeness.plain(label)),
                // "The new mail" is another one tomorrow, "a new mail" is a button.
                !(words.contains("new") && ["row", "link"].contains(role))
            else { return nil }
            return Step(role: role, label: label)
        }
        // Twice the same thing: the first time it did not work.
        guard steps.count == did.count, steps.count == 1 || steps[0] != steps[1] else { return nil }
        let named = Set(steps.flatMap { Likeness.plain($0.label ?? "") }).subtracting(Reflexes.verbs).subtracting(small)
        return Habit(words: words, app: app, steps: steps, sure: !named.isDisjoint(with: words.map { $0.lowercased() }))
    }

    /// Only those that type, send, delete and close nothing.
    private static func isShortcut(_ key: String, _ held: [String]) -> Bool {
        !held.contains("alt") && (held.contains("meta") || held.contains("ctrl") ? withCommand : alone).contains(key)
    }

    /// The words that count, or nil when the sentence means something else each time, asks something or is dangerous.
    static func phrase(_ text: String) -> [String]? {
        var said: [String] = []
        for (at, raw) in text.split(whereSeparator: \.isWhitespace).enumerated() {
            let isName = at > 0 && raw.first(where: \.isLetter)?.isUppercase == true
            said += Likeness.plain(String(raw)).map { isName && $0 != "i" && $0.first!.isLetter ? $0.capitalized : $0 }
        }
        let plain = said.map { $0.lowercased() }
        guard moment.isDisjoint(with: plain) else { return nil }
        var start = 0
        while let lead = Reflexes.leadIns.first(where: { plain[start...].starts(with: $0) }) { start += lead.count }
        let isPolite = ["can", "could", "would", "will"].contains { plain[..<start].contains($0) }
        guard start < said.count, !asks.contains(plain[start]), isPolite || !text.hasSuffix("?") else { return nil }
        said = Array(said[start...])
        while let last = said.last, Reflexes.tails.contains(last.lowercased()) { said.removeLast() }
        said.removeAll { fillers.contains($0.lowercased()) }
        // Only now, since "okay" alone is a yes.
        return (2...12).contains(said.count) && !Risky.isRisky(said.joined(separator: " ")) ? said : nil
    }

    /// The same words. The recogniser may have written one of them a little differently, but not one that decides.
    static func isSame(_ a: [String], _ b: [String]) -> Bool {
        guard a.count == b.count else { return false }
        var slips = 0
        for (one, other) in zip(a, b) where one != other && one.lowercased() != other.lowercased() {
            slips += 1
            guard slips == 1, !decides(one), !decides(other), Likeness.isSpelling(one, of: other) else { return false }
        }
        return true
    }

    private static func decides(_ word: String) -> Bool {
        word.first?.isUppercase == true || word.contains(where: \.isNumber) || deciding.contains(word)
    }

    private static func list(_ words: String) -> Set<String> { Set(words.split(separator: " ").map(String.init)) }

    private static let moment = list("""
        this that these those it its he him his she her hers they them their theirs here there last latest newest recent next previous \
        first 1st second 2nd third 3rd again other another same current today tonight tomorrow yesterday \
        monday tuesday wednesday thursday friday saturday sunday weekend
        """)
    private static let asks = list("what whats why how when who whos whose which where wheres is are was were am do does did has have should shall")
    private static let against = list("no nope not dont undo stop wrong instead rather meant mistake revert cancel")
    private static let fillers = list("the a an please just now um uh eyeline claude codex")
    private static let small = list("the a an me my our to in on of at and or with from for by all view")
    /// Names, numbers and these have to be heard exactly.
    private static let deciding = list("""
        red green blue yellow black white brown pink purple violet orange grey gray gold silver \
        january february march april may june july august september october november december \
        left right up down on off in out open close show hide start stop play pause mute unmute lock unlock more less bigger smaller larger \
        big small higher lower louder quieter light dark brighter darker before after back forward top bottom above below old new add remove \
        enable disable expand collapse connect disconnect zoom with without
        """)
    /// It keeps passwords, by its name.
    static func isVault(_ app: String) -> Bool { vaults.contains(where: app.lowercased().contains) }
    /// The same as in `src/mcp/tools.rs`.
    private static let vaults = [
        "bitwarden", "lastpass", "dashlane", "keepass", "enpass", "nordpass", "proton pass", "protonpass", "roboform", "seahorse", "kwallet",
        // The two of a Mac are called differently in every language, as their bundles say. First Passwords, and with it 1Password.
        "passw", "passord", "contrase", "mots de passe", "senhas", "palavras‑passe", "wachtwoorden", "lösenord", "adgangskoder", "salasanat",
        "hasła", "hesla", "heslá", "gesla", "lozinke", "jelszavak", "parole", "parolalar", "mật khẩu", "kata sandi", "kata laluan",
        "пароли", "паролі", "συνθηματικά", "סיסמאות", "كلمات السر", "पासवर्ड", "รหัสผ่าน", "パスワード", "암호", "密码", "密碼",
        // Then Keychain Access.
        "keychain", "schlüsselbund", "trousseau", "llaveros", "clauers", "portachiavi", "porta‑chaves", "às chaves", "sleutelhanger",
        "nyckelhanterare", "nøkkelring", "nøglering", "avainnippu", "pęku kluczy", "klíčenka", "kľúčenka", "verig ključev",
        "privjesku ključeva", "kulcskarika", "portchei", "anahtar zinciri", "chuỗi khóa", "rantai kunci", "связка ключей", "ключар",
        "κλειδοθήκη", "צרור המפתחות", "سلسلة المفاتيح", "कीचेन", "พวงกุญแจ", "キーチェーン", "키체인", "钥匙串", "鑰匙圈",
    ]
    private static let withCommand = list("f l n t o r b i u p k j g 0 1 2 3 4 5 6 7 8 9 = + - [ ] , up down left right home end pageup pagedown")
    private static let alone = list("playpause up down left right home end pageup pagedown f5 f11")
}
