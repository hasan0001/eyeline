import BarCore
import NaturalLanguage

/// What it takes to notice Bengali and to understand its simplest words. The recogniser of macOS writes it in Latin letters, with
/// the English words that people put in between: "Chrome ta open koro". It writes English as English.
enum Bengali {
    /// The English ear was not sure, and wrote words that are none: "Amibolchi Ajke". Costs less than a millisecond. `isWhole`:
    /// the person has paused. In the middle of a word English can look strange too.
    static func isLikely(_ guess: String, certainty: Float, isWhole: Bool) -> Bool {
        guard certainty < (isWhole ? 0.88 : 0.8) else { return false }
        let (strange, all) = strangeWords(guess)
        guard isWhole else { return all > 1 && strange * 3 > all }
        return strange > 0 && strange * 5 >= all || certainty < 0.6 && all > 2
    }

    /// Whether `heard`, by the recogniser for Bengali, is Bengali. `guess` is what the English ear wrote for the same sound.
    static func isBengali(_ heard: String, certainty: Double, guess: String) -> Bool {
        if meansStop(heard) { return true }
        let said = words(heard), sure = said.count { known.contains($0) || ($0.count > 4 && $0.hasSuffix("gulo")) }
        guard let last = said.last, sure > 0, certainty >= 0.2 else { return false }
        // "Undo that" can sound like "... dao".
        if said.count < 3, sure == 1, said.contains("dao") { return false }
        let small = said.count { short.contains($0) }, order = orders.contains(last) ? 2 : 0
        let holding = 2 * said.count { english.contains($0) } + words(guess).count { english.contains($0) }
        let bengali = 2 * sure + small + order
        return bengali > holding && Double(bengali) >= 0.66 * Double(said.count)
    }

    /// It should stop, and nothing else: "accha, thamo", "Eyeline, thamo".
    static func meansStop(_ text: String) -> Bool {
        var said = words(text).filter { !around.contains($0) }
        if said.count > 2, said[1] == "line" { said.removeFirst(2) }
        guard !said.isEmpty else { return false }
        return stops.contains(said.joined(separator: " "))
            // It hears "thamo" in many ways, and no other word begins like that.
            || said.allSatisfy { $0.hasPrefix("tham") || $0.hasPrefix("thaam") || ["thak", "thaak", "tha"].contains($0) }
    }

    /// The other ear does not know Eyeline's name. The English one does, in Bengali too.
    static func withName(_ heard: String, guess: String) -> String {
        callsByName(guess) && !callsByName(heard) ? "Eyeline, " + heard : heard
    }

    /// Nothing is missing. A Bengali order ends with its verb.
    static func isWhole(_ text: String) -> Bool {
        text.hasSuffix("?") || words(text).last.map(orders.contains) ?? false || meansStop(text)
    }

    private static func words(_ text: String) -> [String] { text.lowercased().split { !$0.isLetter && $0 != "'" }.map(String.init) }

    /// How many of the words English does not have, and how many there are.
    private static func strangeWords(_ text: String) -> (strange: Int, all: Int) {
        let tagger = NLTagger(tagSchemes: [.lemma]), whole = text.startIndex..<text.endIndex
        tagger.string = text
        tagger.setLanguage(.english, range: whole)
        var strange = 0, all = 0
        tagger.enumerateTags(in: whole, unit: .word, scheme: .lemma, options: [.omitPunctuation, .omitWhitespace]) { tag, range in
            if text[range].contains(where: \.isLetter) {
                all += 1
                if tag?.rawValue.isEmpty ?? true, text[range].lowercased() != "eyeline" { strange += 1 }
            }
            return true
        }
        return (strange, all)
    }

    private static func list(_ words: String) -> Set<String> { Set(words.split(whereSeparator: \.isWhitespace).map(String.init)) }

    private static let orders = list("""
        koro korun koris dao daao dio diyo jao jaao jeo nao nin niyo dekhao dekho bolo boloto kholo khulo lekho pathao
        banao rakho thako thamo janao chalao shono shuno shonao shunao poro poru chapo chepo khojo khonjo aano namo
        namao otho othao komao barao badlao bodlao sorao shorao agao pichao felo feluk katho kato lagao basao boshao
        charo mochho mucho sajao bujhao
        """)

    /// Only what English never has, as this recogniser writes it.
    private static let known = orders.union(list("""
        kore korbe korbo korche korchi korcho korchho korte kora korlam korecho korechi korechhe koreche korish koriye
        korano dekhe dekhi dekha dekhte dekhachche dekhabe bole bolun bolto bolchi bolche bolte bolbe jabe jabo
        jachche jaschche jacche jaay diye dite dibe diyechhe diyeche dichche niye nite nibe niyechhe pathiye pathate
        pathano pathabe baniye banate khola khule khulte lekha lekhata likhe likhte likhbe rakhte rakhbe thakbe thake
        thakte thamao thaamo aschi ashchi ashche asbe ashbe esho eshe porte pora parchi parchho paren jani janen janto
        cholo chole cholche chalu shunechi shona khunje khuje bujhe bujhchi bujhchho dhoro dhore thaamu thama thamon
        khamon bondho bandho hoyeche hoyechhe hobe holo hocche hochche lagbe lagbena chalate parbe parbo amar amake
        amakey ami amra amader tumi tomar tomake tomra apni apnar apnake tar taake tader oder keu kichu kichhu ei eita
        eta etar oi oita ota otar ekta akta ektu ekhan ekhane ekhon ekhono ekhoni jokhon tokhon kokhon ajke aajke
        aajker ajker kalke kalker gatokal agamikal ache achey achhe achhey nei gulo gula theke thekey shesh notun
        natun choto chhoto boro baro thik bhul niche nichey upore opore ager agey arekta abar shob sob keno kothay
        kothaay kemon jonno janya janno prothom ditiyo sathe shathe shonge motoi khub onek anek shudhu sudhu arek onno
        anya koto kotota kotogulo koyta koita konta konti kothao dorkar darkar lagche somoy shomoy somossa shomossha
        shuntey shunte pachchho pachho pachchhi pachchi kaaj kaj naam gaan chhobi chobi khoj ber bujhte bujhiye accha
        achha achchha tarpor kintu sakale sokale shokale bikele dupure raate pashe pasher majhe bodole muche porer
        tarpore sundar shundor bhalo valo kharap taka lal neel shada kalo
        """))
    /// These too, but they are short, and other words can sound like them.
    private static let short = list("""
        ta ke na ar aar je te er kon ek dui tin panch dosh din ki ra dan bam ba o age dike hole pore moto mato
        """)

    /// The words that hold every English sentence together.
    private static let english = list("""
        the an is was were it its i'm you we they me my your his her our this that these those and or but of in on at
        for from with by as if than then there here what what's which who where when why how not don't yes do does did
        have has had be been can could would should will please
        """)

    private static let stops: Set = [
        "bondho koro", "bandho koro", "kotha bondho koro", "chup", "chup koro", "chup thako", "stop koro", "khamon", "khamo",
        "thak lagbe na", "ar na", "bad dao", "baad dao",
    ]
    /// What people say around it.
    private static let around = list("accha achha achchha acha ektu ebar ekhon please eyeline okay ok hoyechhe hoyeche na")
}
